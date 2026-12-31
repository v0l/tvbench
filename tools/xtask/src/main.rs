use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

type Res<T> = Result<T, String>;

#[derive(Deserialize, Clone)]
struct Build {
    name: String,
    args: Vec<String>,
    bins: Vec<String>,
}

#[derive(Deserialize, Clone)]
struct Target {
    triple: String,
    host: String,
    packagers: Vec<String>,
    deb_arch: Option<String>,
    #[serde(default)]
    elf_machine: String,
    linker: Option<String>,
    #[serde(default)]
    strip: String,
    sysroot: Option<String>,
    ffmpeg: Option<String>,
    #[serde(default)]
    max_mb: u64,
    #[serde(default)]
    max_glibc: String,
    libs_file: Option<String>,
    checks: Vec<String>,
    #[serde(default)]
    build: Vec<Build>,
    needs: Option<String>,
    board: Option<String>,
    #[serde(default)]
    rustflags: Vec<String>,
}

struct Ctx {
    repo: PathBuf,
    name: String,
    t: Target,
    release: bool,
    profile: &'static str,
    epoch: String,
    commit: String,
    version: String,
    target_dir: PathBuf,
    dist: PathBuf,
}

fn sh(cmd: &mut Command) -> Res<String> {
    let out = cmd
        .output()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    if !out.status.success() {
        return Err(format!(
            "{:?} failed: {}",
            cmd.get_program(),
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn run(cmd: &mut Command) -> Res<()> {
    let status = cmd
        .status()
        .map_err(|e| format!("{:?}: {e}", cmd.get_program()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{:?} exited with {status}", cmd.get_program()))
    }
}

fn which(name: &str) -> bool {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
        .unwrap_or(false)
}

fn first_line(cmd: &mut Command) -> String {
    sh(cmd)
        .ok()
        .and_then(|s| s.lines().next().map(str::to_string))
        .unwrap_or_default()
}

fn host_os() -> &'static str {
    match std::env::consts::OS {
        "macos" => "macos",
        "windows" => "windows",
        _ => "linux",
    }
}

fn env_or(name: &str, default: String) -> String {
    std::env::var(name).unwrap_or(default)
}

fn jobs() -> String {
    if let Ok(j) = std::env::var("CARGO_BUILD_JOBS") {
        return j;
    }
    let kb = fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("MemAvailable:"))
                .and_then(|l| {
                    l.split_whitespace()
                        .nth(1)
                        .and_then(|v| v.parse::<u64>().ok())
                })
        })
        .unwrap_or(9 * 1024 * 1024);
    (kb / (3 * 1024 * 1024)).clamp(1, 3).to_string()
}

fn workspace_version(repo: &Path) -> Res<String> {
    let text = fs::read_to_string(repo.join("Cargo.toml")).map_err(|e| e.to_string())?;
    let doc: toml::Table = text.parse().map_err(|e: toml::de::Error| e.to_string())?;
    doc["workspace"]["package"]["version"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| "no workspace version".to_string())
}

fn sysroot_identity(root: &Path) -> Res<String> {
    let mut names: Vec<String> = Vec::new();
    for dir in ["usr/lib", "lib"] {
        let Ok(entries) = fs::read_dir(root.join(dir)) else {
            continue;
        };
        for sub in entries.flatten() {
            for lib in ["libc.so.6", "libm.so.6"] {
                let p = sub.path().join(lib);
                if p.exists() {
                    names.push(sha256_file(&p)?);
                }
            }
        }
    }
    names.sort();
    Ok(names.join(","))
}

fn sysroot_compiler_flags(sysroot: &Path, multi: &str) -> String {
    format!(
        "--sysroot={r} -isystem {r}/usr/include/{multi} -isystem {r}/usr/include -U_TIME_BITS -U_FILE_OFFSET_BITS -B{r}/usr/lib/{multi} -L{r}/lib/{multi} -Wl,-rpath-link,{r}/lib/{multi}",
        r = sysroot.display(),
    )
}

fn sysroot_compiler(dir: &Path, cc: &str, sysroot: &Path, multi: &str) -> Res<()> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let real = std::env::var_os("PATH")
        .and_then(|p| {
            std::env::split_paths(&p)
                .map(|d| d.join(cc))
                .find(|f| f.is_file() && f.parent() != Some(dir))
        })
        .ok_or_else(|| format!("{cc} is not on PATH"))?;
    let wrapper = dir.join(cc);
    fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec {} {} \"$@\"\n",
            real.display(),
            sysroot_compiler_flags(sysroot, multi),
        ),
    )
    .map_err(|e| e.to_string())?;
    run(Command::new("chmod").arg("755").arg(&wrapper))
}

fn sha256_file(p: &Path) -> Res<String> {
    let bytes = fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

fn load_targets(repo: &Path) -> Res<BTreeMap<String, Target>> {
    let text =
        fs::read_to_string(repo.join("targets.toml")).map_err(|e| format!("targets.toml: {e}"))?;
    toml::from_str(&text).map_err(|e| format!("targets.toml: {e}"))
}

fn version_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let p = |s: &str| {
        s.split('.')
            .filter_map(|n| n.parse::<u64>().ok())
            .collect::<Vec<_>>()
    };
    p(a).cmp(&p(b))
}

impl Ctx {
    fn target_env(&self, cmd: &mut Command) -> Res<()> {
        let up = self.t.triple.to_uppercase().replace('-', "_");
        let low = self.t.triple.replace('-', "_");
        let mut flags = vec![
            format!("--remap-path-prefix={}=/src", self.repo.display()),
            format!(
                "--remap-path-prefix={}=/cargo",
                env_or(
                    "CARGO_HOME",
                    format!("{}/.cargo", env_or("HOME", String::new()))
                )
            ),
        ];
        flags.extend(self.t.rustflags.iter().cloned());
        if let Some(l) = &self.t.linker {
            cmd.env(format!("CARGO_TARGET_{up}_LINKER"), l);
            cmd.env(format!("CC_{low}"), l);
        }
        if let Some(arch) = &self.t.sysroot {
            let root = sysroot_dir(&self.repo, arch)?;
            let multi = multiarch(&self.t.triple);
            if let Some(cc) = self.t.linker.clone() {
                let bin = self.target_dir.join("toolchain");
                sysroot_compiler(&bin, &cc, &root, &multi)?;
                let path = std::env::var("PATH").unwrap_or_default();
                cmd.env("PATH", format!("{}:{path}", bin.display()));
                cmd.env(format!("CARGO_TARGET_{up}_LINKER"), bin.join(&cc));
                cmd.env(format!("CC_{low}"), bin.join(&cc));
            }
            sysroot_pkg_config(cmd, &root, &multi);
            cmd.env(
                "BINDGEN_EXTRA_CLANG_ARGS",
                format!(
                    "--sysroot={r} --target={multi} -I{r}/usr/include/{multi}",
                    r = root.display()
                ),
            );
            flags.push(format!("-Clink-arg=--sysroot={}", root.display()));
            flags.push(format!(
                "-Clink-arg=-Wl,-rpath-link,{}/usr/lib/{multi}",
                root.display()
            ));
        }
        if let Some(prefix) = self.ffmpeg_prefix()? {
            cmd.env("FFMPEG_DIR", &prefix);
            flags.push("-Clink-arg=-Wl,-rpath,$ORIGIN/lib".to_string());
            flags.push(format!(
                "-Clink-arg=-Wl,-rpath-link,{}/lib",
                prefix.display()
            ));
        }
        cmd.env(format!("CARGO_TARGET_{up}_RUSTFLAGS"), flags.join(" "));
        Ok(())
    }

    fn ffmpeg_prefix(&self) -> Res<Option<PathBuf>> {
        let Some(os) = &self.t.ffmpeg else {
            return Ok(None);
        };
        let script = lumina_source(&self.repo)?.join("scripts/build-ffmpeg.sh");
        let sysroot = match &self.t.sysroot {
            Some(arch) => Some(sysroot_dir(&self.repo, arch)?),
            None => None,
        };
        let compiler = self.t.linker.clone().filter(|_| sysroot.is_some());
        let mut key = fs::read(&script).map_err(|e| format!("{}: {e}", script.display()))?;
        if let (Some(root), Some(cc)) = (&sysroot, &compiler) {
            key.extend(sysroot_identity(root)?.bytes());
            key.extend(first_line(Command::new(cc).arg("--version")).bytes());
            key.extend(sh(Command::new(cc).arg("-dumpspecs"))?.bytes());
        }
        let hash = format!("{:x}", Sha256::digest(key));
        let root = PathBuf::from(env_or("TVBENCH_TARGET_ROOT", cache_root()));
        let prefix = root.join(format!("ffmpeg-{os}-{}", &hash[..12]));
        if prefix.join("COPYING.LGPLv2.1").exists() {
            return Ok(Some(prefix));
        }
        let work = root.join(format!("ffmpeg-{os}-work"));
        let _ = fs::remove_dir_all(&work);
        let mut build = Command::new("bash");
        build
            .arg(&script)
            .arg(&prefix)
            .arg(&work)
            .env("FFMPEG_TARGET_OS", os)
            .env("JOBS", jobs());
        if let (Some(root_dir), Some(cc)) = (&sysroot, &compiler) {
            let bin = root.join(format!("ffmpeg-{os}-toolchain"));
            sysroot_compiler(&bin, cc, root_dir, &multiarch(&self.t.triple))?;
            let path = std::env::var("PATH").unwrap_or_default();
            build.env("PATH", format!("{}:{path}", bin.display()));
            sysroot_pkg_config(&mut build, root_dir, &multiarch(&self.t.triple));
        }
        run(&mut build)?;
        let _ = fs::remove_dir_all(&work);
        Ok(Some(prefix))
    }

    fn cargo(&self, b: &Build) -> Res<()> {
        let mut cmd = Command::new("cargo");
        cmd.current_dir(&self.repo)
            .arg("build")
            .arg("--locked")
            .args(["--target", &self.t.triple])
            .args(&b.args);
        if self.profile == "release" {
            cmd.arg("--release");
        }
        cmd.env("CARGO_TARGET_DIR", &self.target_dir)
            .env("CARGO_BUILD_JOBS", jobs());
        if std::env::var_os("RUSTC_WRAPPER").is_none() && which("sccache") {
            cmd.env("RUSTC_WRAPPER", "sccache");
        }
        self.target_env(&mut cmd)?;
        run(&mut cmd)
    }

    fn bins_dir(&self, flavour: &str) -> PathBuf {
        self.dist.join(".work").join("bins").join(flavour)
    }

    fn stage_bins(&self, b: &Build) -> Res<()> {
        let dir = self.bins_dir(&b.name);
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        for bin in &b.bins {
            let name = format!("{bin}{}", self.exe());
            let from = self
                .target_dir
                .join(&self.t.triple)
                .join(self.profile)
                .join(&name);
            let to = dir.join(&name);
            fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
            if !self.t.strip.is_empty() {
                let _ = Command::new(&self.t.strip)
                    .arg("--strip-all")
                    .arg(&to)
                    .status();
            }
        }
        Ok(())
    }

    fn exe(&self) -> &'static str {
        if self.t.triple.contains("windows") {
            ".exe"
        } else {
            ""
        }
    }

    fn deb_version(&self) -> String {
        if self.release {
            return self.version.clone();
        }
        let count = sh(Command::new("git")
            .current_dir(&self.repo)
            .args(["rev-list", "--count", "HEAD"]))
        .unwrap_or_else(|_| "0".into());
        format!("{}+git{count}", self.version)
    }

    fn package(&self, p: &str) -> Res<()> {
        let work = self.dist.join(".work");
        match p {
            "deb" => run(Command::new(self.repo.join("scripts/build-deb.sh"))
                .env("TVBENCH_BIN_DIR", self.bins_dir("plain"))
                .env("TVBENCH_OS_BIN_DIR", self.bins_dir("os"))
                .env("TVBENCH_DEB_OUT", &self.dist)
                .env("TVBENCH_DEB_WORK", work.join("deb"))
                .env(
                    "TVBENCH_DEB_ARCH",
                    self.t.deb_arch.clone().unwrap_or_default(),
                )
                .env("TVBENCH_ELF_MACHINE", &self.t.elf_machine)
                .env("TVBENCH_STRIP", &self.t.strip)
                .env("TVBENCH_VERSION", self.deb_version())
                .env("SOURCE_DATE_EPOCH", &self.epoch)),
            "ipk" => {
                let mut cmd = Command::new(self.repo.join("scripts/webos-package.sh"));
                cmd.env("WEBOS_BIN", self.bins_dir("plain").join("tvbench"))
                    .env("WEBOS_PKG_OUT", &self.dist)
                    .env("SOURCE_DATE_EPOCH", &self.epoch);
                if let Some(prefix) = self.ffmpeg_prefix()? {
                    cmd.env("WEBOS_FFMPEG", prefix)
                        .env("WEBOS_STRIP", &self.t.strip)
                        .env(
                            "WEBOS_LICENCE_SCRIPT",
                            lumina_source(&self.repo)?
                                .join("scripts/write-third-party-licenses.sh"),
                        );
                }
                run(&mut cmd)
            }
            "bin" => self.bin(),
            "tar" => self.tarball(),
            "image" => self.image(),
            other => Err(format!("unknown packager {other}")),
        }
    }

    fn bin(&self) -> Res<()> {
        let ext = if self.t.triple.contains("windows") {
            ".exe"
        } else {
            ""
        };
        for b in &self.t.build {
            for bin in &b.bins {
                let from = self.bins_dir(&b.name).join(format!("{bin}{ext}"));
                let to = self
                    .dist
                    .join(format!("{bin}-{}-{}{ext}", self.version, self.name));
                fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
            }
        }
        Ok(())
    }

    fn image(&self) -> Res<()> {
        let board = self.t.board.clone().unwrap_or_default();
        let needs = self.t.needs.clone().unwrap_or_default();
        let debs = self.dist.parent().unwrap().join(&needs);
        run(Command::new(self.repo.join("scripts/build-rpi-image.sh"))
            .arg(&board)
            .env("TVBENCH_DEB_DIR", &debs)
            .env(
                "TVBENCH_IMAGE_OUT",
                self.dist.join(format!("tvbench-{board}.img")),
            )
            .env("TVBENCH_SOURCE_TABLE", self.dist.join(".work/source.table"))
            .env("SOURCE_DATE_EPOCH", &self.epoch))
    }

    fn tarball(&self) -> Res<()> {
        let stage = self
            .dist
            .join(".work")
            .join("tar")
            .join(format!("tvbench-{}", self.version));
        fs::create_dir_all(stage.join("bench")).map_err(|e| e.to_string())?;
        for bin in ["tvbench", "tvbench-bench"] {
            fs::copy(self.bins_dir("plain").join(bin), stage.join(bin))
                .map_err(|e| e.to_string())?;
        }
        for e in fs::read_dir(self.repo.join("dist/bench")).map_err(|e| e.to_string())? {
            let p = e.map_err(|e| e.to_string())?.path();
            fs::copy(&p, stage.join("bench").join(p.file_name().unwrap()))
                .map_err(|e| e.to_string())?;
        }
        fs::copy(self.repo.join("LICENSE"), stage.join("LICENSE")).map_err(|e| e.to_string())?;
        if let Some(prefix) = self.ffmpeg_prefix()? {
            run(Command::new(self.repo.join("scripts/bundle-ffmpeg.sh"))
                .arg(&prefix)
                .arg(&stage)
                .arg(&self.t.strip)
                .arg(lumina_source(&self.repo)?.join("scripts/write-third-party-licenses.sh")))?;
        }
        let out = self
            .dist
            .join(format!("tvbench-{}-{}.tar.gz", self.version, self.name));
        let script = format!(
            "tar --sort=name --owner=0 --group=0 --numeric-owner --mtime=@{} -C '{}' -cf - tvbench-{} | gzip -9n > '{}'",
            self.epoch,
            stage.parent().unwrap().display(),
            self.version,
            out.display()
        );
        run(Command::new("bash").args(["-c", &script]))
    }

    fn elf_checks(&self, bin: &Path) -> Res<()> {
        let h = sh(Command::new("readelf").arg("-h").arg(bin))?;
        let machine = h
            .lines()
            .find_map(|l| l.trim().strip_prefix("Machine:"))
            .unwrap_or("")
            .trim();
        if machine != self.t.elf_machine {
            return Err(format!(
                "{} is {machine}, want {}",
                bin.display(),
                self.t.elf_machine
            ));
        }
        let size = fs::metadata(bin).map_err(|e| e.to_string())?.len();
        if size > self.t.max_mb * 1024 * 1024 {
            return Err(format!(
                "{} is {size} bytes, over the {} MB budget",
                bin.display(),
                self.t.max_mb
            ));
        }
        let dynamic = sh(Command::new("readelf").arg("-d").arg(bin))?;
        if let Some(file) = &self.t.libs_file {
            let mut allowed =
                fs::read_to_string(self.repo.join(file)).map_err(|e| e.to_string())?;
            if let Some(prefix) = self.ffmpeg_prefix()? {
                for e in fs::read_dir(prefix.join("lib")).map_err(|e| e.to_string())? {
                    allowed.push('\n');
                    allowed.push_str(&e.map_err(|e| e.to_string())?.file_name().to_string_lossy());
                }
            }
            for l in dynamic.lines().filter(|l| l.contains("(NEEDED)")) {
                let lib = l
                    .split('[')
                    .nth(1)
                    .and_then(|s| s.split(']').next())
                    .unwrap_or("");
                if !allowed.lines().any(|a| a == lib) {
                    return Err(format!("{} needs {lib}, not in {file}", bin.display()));
                }
            }
        }
        let syms = sh(Command::new("readelf").args(["--dyn-syms", "-W"]).arg(bin))?;
        let newest = syms
            .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
            .filter_map(|w| w.strip_prefix("GLIBC_"))
            .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()))
            .max_by(|a, b| version_cmp(a, b));
        if let Some(n) = newest
            && version_cmp(n, &self.t.max_glibc) == std::cmp::Ordering::Greater
        {
            return Err(format!(
                "{} needs glibc {n}, the limit is {}",
                bin.display(),
                self.t.max_glibc
            ));
        }
        Ok(())
    }

    fn checks(&self) -> Res<()> {
        for check in &self.t.checks {
            match check.as_str() {
                "elf" => {
                    for b in &self.t.build {
                        for bin in &b.bins {
                            self.elf_checks(&self.bins_dir(&b.name).join(bin))?;
                        }
                    }
                }
                "no-gpl" => {
                    let mut cmd = Command::new(self.repo.join("scripts/check-no-gpl-ffmpeg.sh"));
                    if let Some(prefix) = self.ffmpeg_prefix()? {
                        cmd.arg(prefix);
                    }
                    run(&mut cmd)?
                }
                "os-binary" => {
                    for b in &self.t.build {
                        let want = if b.name == "os" { "os" } else { "plain" };
                        run(Command::new(self.repo.join("scripts/check-os-binary.sh"))
                            .arg(self.bins_dir(&b.name).join("tvbench"))
                            .arg(want))?;
                    }
                }
                "smoke" => {
                    let bin = self
                        .bins_dir("plain")
                        .join(format!("tvbench{}", self.exe()));
                    let mut cmd = Command::new(&bin);
                    if let Some(prefix) = self.ffmpeg_prefix()? {
                        cmd.env("LD_LIBRARY_PATH", prefix.join("lib"));
                    }
                    let out = sh(cmd.arg("--version"))?;
                    if !out.contains(&self.version) {
                        return Err(format!("--version printed '{out}'"));
                    }
                }
                "tar-contents" => {
                    run(Command::new(self.repo.join("scripts/check-tarball.sh"))
                        .arg(
                            self.dist
                                .join(format!("tvbench-{}-{}.tar.gz", self.version, self.name)),
                        )
                        .arg(&self.version)
                        .arg(if self.t.checks.iter().any(|c| c == "smoke") {
                            "run"
                        } else {
                            "no-run"
                        }))?;
                }
                "deb-contents" => {
                    let arch = self.t.deb_arch.clone().unwrap_or_default();
                    let v = self.deb_version();
                    run(Command::new(self.repo.join("scripts/check-deb.sh"))
                        .arg(self.dist.join(format!("tvbench_{v}_{arch}.deb")))
                        .arg(self.dist.join(format!("tvbench-os_{v}_{arch}.deb"))))?;
                }
                "rpi-image" => {
                    let board = self.t.board.clone().unwrap_or_default();
                    run(Command::new(self.repo.join("scripts/check-rpi-image.sh"))
                        .arg(self.dist.join(format!("tvbench-{board}.img")))
                        .arg(self.dist.join(".work/source.table"))
                        .arg(&board))?;
                }
                other => return Err(format!("unknown check {other}")),
            }
            eprintln!("check ok: {check}");
        }
        Ok(())
    }

    fn finish(&self, seconds: u64) -> Res<()> {
        let mut files = vec![];
        for e in fs::read_dir(&self.dist).map_err(|e| e.to_string())? {
            let p = e.map_err(|e| e.to_string())?.path();
            if p.is_file() {
                files.push(p);
            }
        }
        files.sort();
        let mut sums = String::new();
        let mut listed = vec![];
        let mut total = 0;
        for f in &files {
            let name = f.file_name().unwrap().to_string_lossy().to_string();
            let size = fs::metadata(f).map_err(|e| e.to_string())?.len();
            let sha = sha256_file(f)?;
            sums.push_str(&format!("{sha}  {name}\n"));
            listed.push(serde_json::json!({"name": name, "bytes": size, "sha256": sha}));
            total += size;
        }
        fs::write(self.dist.join("SHA256SUMS"), sums).map_err(|e| e.to_string())?;
        let features: Vec<&String> = self.t.build.iter().flat_map(|b| &b.args).collect();
        let info = serde_json::json!({
            "target": self.name,
            "triple": self.t.triple,
            "version": self.version,
            "commit": self.commit,
            "release": self.release,
            "profile": self.profile,
            "build_args": features,
            "rust": first_line(Command::new("rustc").arg("-V")),
            "cargo": first_line(Command::new("cargo").arg("-V")),
            "linker": self.t.linker.as_ref().map(|l| first_line(Command::new(l).arg("--version"))),
            "sccache": if which("sccache") { first_line(Command::new("sccache").arg("--version")) } else { String::new() },
            "source_date_epoch": self.epoch,
            "artifacts": listed,
            "size_bytes": total,
            "build_seconds": seconds,
            "host": format!("{} {} {}", host_os(), std::env::consts::ARCH, first_line(Command::new("uname").arg("-sr"))),
        });
        fs::write(
            self.dist.join("build.json"),
            serde_json::to_string_pretty(&info).unwrap() + "\n",
        )
        .map_err(|e| e.to_string())
    }

    fn run(&self) -> Res<()> {
        let start = Instant::now();
        let _ = fs::remove_dir_all(&self.dist);
        fs::create_dir_all(&self.dist).map_err(|e| e.to_string())?;
        for b in &self.t.build {
            self.cargo(b)?;
            self.stage_bins(b)?;
        }
        self.checks_before_package()?;
        for p in &self.t.packagers {
            self.package(p)?;
        }
        self.checks()?;
        let _ = fs::remove_dir_all(self.dist.join(".work"));
        self.finish(start.elapsed().as_secs())?;
        eprintln!(
            "built {} in {} s: {}",
            self.name,
            start.elapsed().as_secs(),
            self.dist.display()
        );
        Ok(())
    }

    fn checks_before_package(&self) -> Res<()> {
        if !self.t.checks.iter().any(|c| c == "elf") {
            return Ok(());
        }
        for b in &self.t.build {
            for bin in &b.bins {
                self.elf_checks(&self.bins_dir(&b.name).join(bin))?;
            }
        }
        Ok(())
    }
}

fn sysroot_dir(repo: &Path, arch: &str) -> Res<PathBuf> {
    let root = PathBuf::from(env_or(
        "TVBENCH_SYSROOT_ROOT",
        format!("{}/sysroots", cache_root()),
    ));
    let script = repo.join("scripts/make-sysroot.sh");
    let hash = sha256_file(&script)?;
    let dir = root.join(format!("{arch}-{}", &hash[..12]));
    if !dir.join("usr/lib").exists() {
        run(Command::new(&script).arg(arch).arg(&dir))?;
    }
    Ok(dir)
}

fn sysroot_pkg_config(cmd: &mut Command, root: &Path, multi: &str) {
    let pc = format!(
        "{r}/usr/lib/{multi}/pkgconfig:{r}/usr/share/pkgconfig",
        r = root.display()
    );
    cmd.env("PKG_CONFIG_ALLOW_CROSS", "1");
    cmd.env("PKG_CONFIG_SYSROOT_DIR", root);
    cmd.env("PKG_CONFIG_PATH", &pc);
    cmd.env("PKG_CONFIG_LIBDIR", &pc);
}

fn multiarch(triple: &str) -> String {
    let multi = triple.replace("unknown-", "");
    match multi.strip_prefix("armv7-") {
        Some(rest) if rest.ends_with("gnueabi") => format!("arm-{rest}"),
        _ => multi,
    }
}

fn lumina_source(repo: &Path) -> Res<PathBuf> {
    if let Ok(dir) = std::env::var("LUMINA_SRC") {
        return Ok(PathBuf::from(dir));
    }
    let manifest =
        fs::read_to_string(repo.join("crates/tv-app/Cargo.toml")).map_err(|e| e.to_string())?;
    let rev =
        lumina_rev(&manifest).ok_or("no lumina-video-core rev in crates/tv-app/Cargo.toml")?;
    let home = env_or(
        "CARGO_HOME",
        format!("{}/.cargo", env_or("HOME", String::new())),
    );
    let checkouts = PathBuf::from(home).join("git/checkouts");
    for e in fs::read_dir(&checkouts).map_err(|e| format!("{}: {e}", checkouts.display()))? {
        let dir = e.map_err(|e| e.to_string())?.path();
        let name = dir
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let found = dir.join(&rev[..7]);
        if name.starts_with("lumina-video-") && found.join("scripts/build-ffmpeg.sh").exists() {
            return Ok(found);
        }
    }
    Err(format!(
        "no checkout of lumina-video {rev} under {}: run cargo fetch, or set LUMINA_SRC",
        checkouts.display()
    ))
}

fn lumina_rev(manifest: &str) -> Option<String> {
    let line = manifest
        .lines()
        .find(|l| l.starts_with("lumina-video-core"))?;
    let rev = line.split("rev = \"").nth(1)?.split('"').next()?;
    (rev.len() >= 7).then(|| rev.to_string())
}

fn cache_root() -> String {
    if Path::new("/mnt/data/cargo-target").is_dir() {
        "/mnt/data/cargo-target".to_string()
    } else {
        format!(
            "{}/.cache/tvbench",
            env_or("HOME", env_or("USERPROFILE", ".".into()))
        )
    }
}

fn build_one(repo: &Path, name: &str, t: &Target, release: bool, debug: bool) -> Res<()> {
    let epoch = sh(Command::new("git")
        .current_dir(repo)
        .args(["log", "-1", "--format=%ct"]))?;
    let mut commit = sh(Command::new("git")
        .current_dir(repo)
        .args(["rev-parse", "HEAD"]))?;
    if !sh(Command::new("git").current_dir(repo).args([
        "status",
        "--porcelain",
        "--untracked-files=no",
    ]))?
    .is_empty()
    {
        commit.push_str("-dirty");
    }
    let ctx = Ctx {
        repo: repo.to_path_buf(),
        name: name.to_string(),
        t: t.clone(),
        release,
        profile: if debug { "debug" } else { "release" },
        epoch,
        commit,
        version: workspace_version(repo)?,
        target_dir: PathBuf::from(env_or("TVBENCH_TARGET_ROOT", cache_root()))
            .join(format!("tvbench-{}", t.triple)),
        dist: PathBuf::from(env_or(
            "TVBENCH_DIST",
            repo.join("dist").display().to_string(),
        ))
        .join(name),
    };
    ctx.run()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let repo = PathBuf::from(env_or("TVBENCH_REPO", ".".into()));
    let release = args.iter().any(|a| a == "--release");
    let debug = args.iter().any(|a| a == "--debug");
    let words: Vec<&String> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let targets = match load_targets(&repo) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("build: {e}");
            std::process::exit(2);
        }
    };
    let names: Vec<String> = match words.as_slice() {
        [cmd, name] if cmd.as_str() == "build" && name.as_str() == "list" => {
            for (n, t) in &targets {
                println!("{n}\t{}\t{}", t.triple, t.host);
            }
            return;
        }
        [cmd, name] if cmd.as_str() == "build" && name.as_str() == "all" => {
            targets.keys().cloned().collect()
        }
        [cmd, name] if cmd.as_str() == "build" => vec![name.to_string()],
        _ => {
            eprintln!("usage: scripts/build <target|all|list> [--release] [--debug]");
            std::process::exit(2);
        }
    };
    let all = names.len() > 1;
    let mut failed = false;
    let mut skipped = false;
    for n in names {
        let Some(t) = targets.get(&n) else {
            eprintln!("build: no target {n}, see scripts/build list");
            std::process::exit(2);
        };
        if t.host != host_os() {
            eprintln!(
                "build: {n} builds on {}, this host is {}",
                t.host,
                host_os()
            );
            skipped = true;
            continue;
        }
        if let Err(e) = build_one(&repo, &n, t, release, debug) {
            eprintln!("build: {n}: {e}");
            failed = true;
            if !all {
                break;
            }
        }
    }
    if failed {
        std::process::exit(1);
    }
    if skipped && !all {
        std::process::exit(3);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_sysroot_carries_a_library_its_target_builds_itself() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let script = fs::read_to_string(repo.join("scripts/make-sysroot.sh")).unwrap();
        let targets = load_targets(&repo).unwrap();
        let both: Vec<_> = targets
            .values()
            .filter(|t| t.ffmpeg.is_some())
            .filter_map(|t| t.sysroot.as_deref())
            .collect();
        assert!(!both.is_empty());
        for arch in both {
            let arm = script.split(&format!("    {arch})\n")).nth(1).unwrap();
            let packages = arm.split("packages=(").nth(1).unwrap();
            let packages = packages.split(')').next().unwrap();
            let ffmpeg: Vec<_> = packages
                .split_whitespace()
                .filter(|p| {
                    ["libav", "libsw", "libpostproc"]
                        .iter()
                        .any(|l| p.starts_with(l))
                })
                .collect();
            assert!(
                ffmpeg.is_empty(),
                "{arch}: the linker reads the sysroot before FFMPEG_DIR, so these win over the FFmpeg the target builds: {ffmpeg:?}"
            );
        }
    }

    #[test]
    fn the_debian_multiarch_name_follows_the_rust_triple() {
        assert_eq!(multiarch("aarch64-unknown-linux-gnu"), "aarch64-linux-gnu");
        assert_eq!(
            multiarch("armv7-unknown-linux-gnueabi"),
            "arm-linux-gnueabi"
        );
        assert_eq!(
            multiarch("armv7-unknown-linux-gnueabihf"),
            "armv7-linux-gnueabihf"
        );
    }

    #[test]
    fn the_sysroot_compiler_reads_the_targets_headers_before_the_hosts() {
        let flags = sysroot_compiler_flags(Path::new("/sys/root"), "arm-linux-gnueabi");
        let words: Vec<&str> = flags.split(' ').collect();
        let system: Vec<&str> = words
            .windows(2)
            .filter(|w| w[0] == "-isystem")
            .map(|w| w[1])
            .collect();
        assert_eq!(
            system,
            [
                "/sys/root/usr/include/arm-linux-gnueabi",
                "/sys/root/usr/include"
            ],
            "without these the cross compiler's own newer libc headers win and C code links against symbols the target lacks"
        );
        assert!(words.contains(&"--sysroot=/sys/root"));
    }

    #[test]
    fn every_soft_float_abi_target_turns_the_hardware_fpu_on() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let targets = load_targets(&repo).unwrap();
        let soft: Vec<_> = targets
            .iter()
            .filter(|(_, t)| t.triple.ends_with("gnueabi"))
            .collect();
        assert!(!soft.is_empty());
        for (name, t) in soft {
            let flags = t.rustflags.join(" ");
            assert!(flags.contains("-soft-float"), "{name}: {flags}");
            assert!(flags.contains("+vfp3"), "{name}: {flags}");
        }
    }

    #[test]
    fn the_lumina_rev_is_read_from_the_pinned_dependency_line() {
        let manifest = "x = 1\nlumina-video-core = { optional = true, git = \"https://g/l.git\", rev = \"0123456789abcdef\" }\n";
        assert_eq!(lumina_rev(manifest).as_deref(), Some("0123456789abcdef"));
        assert_eq!(lumina_rev("lumina-video-core = { path = \"../l\" }"), None);
    }
}
