use serde::Deserialize;
use std::fmt;
use std::process::Command;

pub const DEFAULT_CEILING_BYTES: u64 = 512 * 1_000_000_000;

const LSBLK_COLUMNS: &str = "NAME,PATH,SIZE,TYPE,RM,RO,TRAN,MODEL,FSTYPE,LABEL,MOUNTPOINTS";
const REMOVABLE_MOUNT_PREFIXES: [&str; 2] = ["/run/media/", "/media/"];
const MEMBER_FSTYPES: [&str; 3] = ["zfs_member", "linux_raid_member", "LVM2_member"];
const VOLUME_TYPES: [&str; 3] = ["lvm", "crypt", "dm"];

#[derive(Debug, Clone, Deserialize)]
pub struct Node {
    pub name: String,
    pub path: Option<String>,
    #[serde(default)]
    pub size: Option<u64>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub rm: bool,
    #[serde(default)]
    pub ro: bool,
    pub tran: Option<String>,
    pub model: Option<String>,
    pub fstype: Option<String>,
    pub label: Option<String>,
    #[serde(default)]
    pub mountpoints: Vec<Option<String>>,
    #[serde(default)]
    pub children: Vec<Node>,
}

#[derive(Debug, Deserialize)]
struct Listing {
    blockdevices: Vec<Node>,
}

impl Node {
    pub fn dev_path(&self) -> String {
        self.path
            .clone()
            .unwrap_or_else(|| format!("/dev/{}", self.name))
    }

    pub fn size_bytes(&self) -> u64 {
        self.size.unwrap_or(0)
    }

    fn walk<'a>(&'a self, out: &mut Vec<&'a Node>) {
        out.push(self);
        for child in &self.children {
            child.walk(out);
        }
    }

    pub fn subtree(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        self.walk(&mut out);
        out
    }

    pub fn mounts(&self) -> Vec<String> {
        self.subtree()
            .iter()
            .flat_map(|node| node.mountpoints.iter().flatten().cloned())
            .collect()
    }

    pub fn partition_labels(&self) -> Vec<String> {
        self.children
            .iter()
            .map(|child| match &child.label {
                Some(label) => label.clone(),
                None => child.fstype.clone().unwrap_or_else(|| "-".to_string()),
            })
            .collect()
    }
}

pub fn parse_listing(json: &str) -> Result<Vec<Node>, String> {
    serde_json::from_str::<Listing>(json)
        .map(|listing| listing.blockdevices)
        .map_err(|err| format!("cannot parse lsblk output: {err}"))
}

pub fn read_listing() -> Result<Vec<Node>, String> {
    let output = Command::new("lsblk")
        .args(["--json", "--bytes", "--output", LSBLK_COLUMNS])
        .output()
        .map_err(|err| format!("cannot run lsblk: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "lsblk failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    parse_listing(&String::from_utf8_lossy(&output.stdout))
}

pub fn read_zpool_members() -> Vec<String> {
    let output = match Command::new("zpool").args(["status", "-LP"]).output() {
        Ok(output) if output.status.success() => output,
        _ => return Vec::new(),
    };
    String::from_utf8_lossy(&output.stdout)
        .split_whitespace()
        .filter(|word| word.starts_with("/dev/"))
        .map(str::to_string)
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    NotADisk(String),
    EmptySlot,
    ReadOnly,
    NotRemovable,
    Nvme,
    TooLarge { size: u64, ceiling: u64 },
    RootDisk(String),
    SystemMount(String),
    ZfsPool(String),
    ArrayOrVolumeMember(String),
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::NotADisk(kind) => write!(f, "not a whole disk (type {kind})"),
            Reason::EmptySlot => write!(f, "no media (size 0)"),
            Reason::ReadOnly => write!(f, "read only device"),
            Reason::NotRemovable => write!(f, "not removable"),
            Reason::Nvme => write!(f, "NVMe disk"),
            Reason::TooLarge { size, ceiling } => {
                write!(
                    f,
                    "size {} is over the ceiling {}",
                    human(*size),
                    human(*ceiling)
                )
            }
            Reason::RootDisk(mount) => write!(f, "holds the root filesystem ({mount})"),
            Reason::SystemMount(mount) => write!(f, "holds a system mount ({mount})"),
            Reason::ZfsPool(what) => write!(f, "member of a ZFS pool ({what})"),
            Reason::ArrayOrVolumeMember(what) => {
                write!(f, "member of an md, LVM or dm volume ({what})")
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allowed,
    Rejected(Vec<Reason>),
}

impl Verdict {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Verdict::Allowed)
    }
}

#[derive(Debug, Clone)]
pub struct Policy {
    pub ceiling_bytes: u64,
    pub zpool_members: Vec<String>,
}

impl Default for Policy {
    fn default() -> Self {
        Policy {
            ceiling_bytes: DEFAULT_CEILING_BYTES,
            zpool_members: Vec::new(),
        }
    }
}

fn is_removable_media_mount(mount: &str) -> bool {
    REMOVABLE_MOUNT_PREFIXES
        .iter()
        .any(|prefix| mount.starts_with(prefix))
}

pub fn judge(disk: &Node, policy: &Policy) -> Verdict {
    let mut reasons = Vec::new();
    if disk.kind != "disk" {
        reasons.push(Reason::NotADisk(disk.kind.clone()));
    }
    if disk.size_bytes() == 0 {
        reasons.push(Reason::EmptySlot);
    }
    if disk.ro {
        reasons.push(Reason::ReadOnly);
    }
    if !disk.rm {
        reasons.push(Reason::NotRemovable);
    }
    if disk.tran.as_deref() == Some("nvme") || disk.name.starts_with("nvme") {
        reasons.push(Reason::Nvme);
    }
    if disk.size_bytes() > policy.ceiling_bytes {
        reasons.push(Reason::TooLarge {
            size: disk.size_bytes(),
            ceiling: policy.ceiling_bytes,
        });
    }
    let nodes = disk.subtree();
    for mount in disk.mounts() {
        if mount == "/" {
            reasons.push(Reason::RootDisk(mount));
        } else if !is_removable_media_mount(&mount) {
            reasons.push(Reason::SystemMount(mount));
        }
    }
    let disk_path = disk.dev_path();
    for node in &nodes {
        if node.fstype.as_deref() == Some("zfs_member") {
            reasons.push(Reason::ZfsPool(format!(
                "{} is zfs_member",
                node.dev_path()
            )));
        } else if let Some(fstype) = node
            .fstype
            .as_deref()
            .filter(|f| MEMBER_FSTYPES.contains(f))
        {
            reasons.push(Reason::ArrayOrVolumeMember(format!(
                "{} is {fstype}",
                node.dev_path()
            )));
        }
        if node.kind.starts_with("raid") || VOLUME_TYPES.contains(&node.kind.as_str()) {
            reasons.push(Reason::ArrayOrVolumeMember(format!(
                "{} is {}",
                node.dev_path(),
                node.kind
            )));
        }
        let node_path = node.dev_path();
        if policy.zpool_members.contains(&node_path) {
            reasons.push(Reason::ZfsPool(format!(
                "{node_path} listed by zpool status"
            )));
        }
    }
    if policy.zpool_members.iter().any(|member| {
        *member == disk_path && !reasons.iter().any(|r| matches!(r, Reason::ZfsPool(_)))
    }) {
        reasons.push(Reason::ZfsPool(format!(
            "{disk_path} listed by zpool status"
        )));
    }
    if reasons.is_empty() {
        Verdict::Allowed
    } else {
        Verdict::Rejected(reasons)
    }
}

pub fn find_disk<'a>(listing: &'a [Node], path: &str) -> Option<&'a Node> {
    listing.iter().find(|disk| disk.dev_path() == path)
}

pub fn unmount_plan(disk: &Node) -> Vec<String> {
    let mut targets: Vec<String> = disk
        .subtree()
        .into_iter()
        .filter(|node| {
            node.mountpoints
                .iter()
                .flatten()
                .any(|m| is_removable_media_mount(m))
        })
        .map(|node| node.dev_path())
        .collect();
    targets.sort();
    targets.dedup();
    targets
}

pub fn human(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn describe(disk: &Node, verdict: &Verdict) -> String {
    let mounts = disk.mounts();
    let mut line = format!(
        "{:<14} {:>9}  {:<6} {:<22} mounts:[{}] parts:[{}]  ",
        disk.dev_path(),
        human(disk.size_bytes()),
        disk.tran.as_deref().unwrap_or("-"),
        disk.model.as_deref().unwrap_or("-").trim(),
        mounts.join(","),
        disk.partition_labels().join(","),
    );
    match verdict {
        Verdict::Allowed => line.push_str("ALLOWED"),
        Verdict::Rejected(reasons) => {
            let text: Vec<String> = reasons.iter().map(Reason::to_string).collect();
            line.push_str(&format!("REFUSED: {}", text.join("; ")));
        }
    }
    line
}
