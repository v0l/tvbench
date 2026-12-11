use std::collections::BTreeMap;
use std::path::Path;

pub type Values = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Url,
    Path,
    Folder,
    Secret,
    Choice,
    Toggle,
    Number,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Store {
    Id,
    Name,
    Enabled,
    Url,
    Path,
    Option,
    Credential,
    Transient,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SignIn {
    None,
    UserPassword,
    QuickConnect,
    Token,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub store: Store,
    pub default: &'static str,
    pub help: &'static str,
    pub required: bool,
    pub choices: &'static [(&'static str, &'static str)],
    pub min: Option<i64>,
    pub max: Option<i64>,
    pub must_exist: bool,
    pub executable: bool,
    pub port: Option<u16>,
    pub internal: bool,
    pub when: Vec<When>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    pub key: &'static str,
    pub any_of: &'static [&'static str],
}

impl When {
    pub fn holds(&self, values: &Values) -> bool {
        let v = values.get(self.key).map(String::as_str).unwrap_or("");
        self.any_of.contains(&v)
    }
}

pub fn all_hold(when: &[When], values: &Values) -> bool {
    when.iter().all(|w| w.holds(values))
}

impl Field {
    pub fn new(key: &'static str, label: &'static str, kind: FieldKind, store: Store) -> Field {
        Field {
            key,
            label,
            kind,
            store,
            default: "",
            help: "",
            required: false,
            choices: &[],
            min: None,
            max: None,
            must_exist: false,
            executable: false,
            port: None,
            internal: false,
            when: Vec::new(),
        }
    }

    pub fn when(mut self, key: &'static str, any_of: &'static [&'static str]) -> Field {
        self.when.push(When { key, any_of });
        self
    }

    pub fn applies(&self, values: &Values) -> bool {
        all_hold(&self.when, values)
    }

    pub fn option(key: &'static str, label: &'static str, kind: FieldKind) -> Field {
        Field::new(key, label, kind, Store::Option)
    }

    pub fn transient(key: &'static str, label: &'static str, kind: FieldKind) -> Field {
        Field::new(key, label, kind, Store::Transient)
    }

    pub fn help(mut self, help: &'static str) -> Field {
        self.help = help;
        self
    }

    pub fn default(mut self, default: &'static str) -> Field {
        self.default = default;
        self
    }

    pub fn required(mut self) -> Field {
        self.required = true;
        self
    }

    pub fn choices(mut self, choices: &'static [(&'static str, &'static str)]) -> Field {
        self.choices = choices;
        self
    }

    pub fn range(mut self, min: i64, max: i64) -> Field {
        self.min = Some(min);
        self.max = Some(max);
        self
    }

    pub fn must_exist(mut self) -> Field {
        self.must_exist = true;
        self
    }

    pub fn executable(mut self) -> Field {
        self.executable = true;
        self
    }

    pub fn port(mut self, port: u16) -> Field {
        self.port = Some(port);
        self
    }

    pub fn internal(mut self) -> Field {
        self.internal = true;
        self
    }

    pub fn is_secret(&self) -> bool {
        self.kind == FieldKind::Secret
    }

    pub fn persisted_in_toml(&self) -> bool {
        matches!(
            self.store,
            Store::Id | Store::Name | Store::Enabled | Store::Url | Store::Path | Store::Option
        )
    }

    pub fn resets(&self) -> bool {
        matches!(self.store, Store::Option | Store::Enabled)
    }

    pub fn choice_label(&self, value: &str) -> String {
        self.choices
            .iter()
            .find(|(v, _)| *v == value)
            .map(|(_, l)| (*l).to_string())
            .unwrap_or_else(|| value.to_string())
    }

    pub fn normalise(&self, text: &str) -> Result<String, String> {
        let t = text.trim();
        if t.is_empty() {
            return if self.required {
                Err(format!("{} is needed", self.label))
            } else {
                Ok(String::new())
            };
        }
        match self.kind {
            FieldKind::Url => check_url(t, self.port),
            FieldKind::Number => {
                let n: i64 = t.parse().map_err(|_| "Enter a whole number".to_string())?;
                if let Some(min) = self.min
                    && n < min
                {
                    return Err(format!("Must be at least {min}"));
                }
                if let Some(max) = self.max
                    && n > max
                {
                    return Err(format!("Must be at most {max}"));
                }
                Ok(n.to_string())
            }
            FieldKind::Folder => {
                if self.must_exist && !Path::new(t).is_dir() {
                    return Err("That folder does not exist".into());
                }
                Ok(t.to_string())
            }
            FieldKind::Path => {
                if self.must_exist {
                    let p = Path::new(t);
                    if !p.exists() {
                        return Err("That file does not exist".into());
                    }
                    if self.executable && !is_executable(p) {
                        return Err("That file cannot be run".into());
                    }
                }
                Ok(t.to_string())
            }
            FieldKind::Choice => {
                if self.choices.iter().any(|(v, _)| *v == t) {
                    Ok(t.to_string())
                } else {
                    Err("Pick one of the listed values".into())
                }
            }
            FieldKind::Toggle => match t {
                "true" | "false" => Ok(t.to_string()),
                _ => Err("Must be on or off".into()),
            },
            FieldKind::Text | FieldKind::Secret => Ok(t.to_string()),
        }
    }
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.is_file()
        && std::fs::metadata(p)
            .map(|m| m.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

pub fn check_url(text: &str, default_port: Option<u16>) -> Result<String, String> {
    let t = text.trim().trim_end_matches('/');
    if t.is_empty() || t.contains(char::is_whitespace) {
        return Err("Enter an address such as http://192.168.1.10:8096".into());
    }
    let (scheme, rest, typed_scheme) = match t.split_once("://") {
        Some((s, r)) if s == "http" || s == "https" => (s, r, true),
        Some(_) => return Err("Use an http or https address".into()),
        None => ("http", t, false),
    };
    let (host_part, path) = match rest.split_once('/') {
        Some((h, p)) => (h, format!("/{p}")),
        None => (rest, String::new()),
    };
    if host_part.is_empty() {
        return Err("The address has no host".into());
    }
    let mut has_port = false;
    if let Some((host, port)) = host_part.rsplit_once(':')
        && !host.is_empty()
        && !host.ends_with(':')
    {
        match port.parse::<u32>() {
            Ok(n) if (1..=65535).contains(&n) => has_port = true,
            Ok(_) => return Err("The port must be between 1 and 65535".into()),
            Err(_) if port.is_empty() => return Err("The port is empty".into()),
            Err(_) => return Err("The port must be a number".into()),
        }
    }
    if has_port || typed_scheme {
        return Ok(format!("{scheme}://{host_part}{path}"));
    }
    match default_port {
        Some(port) => Ok(format!("{scheme}://{host_part}:{port}{path}")),
        None => Ok(format!("{scheme}://{host_part}{path}")),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Action {
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub when: Vec<When>,
    pub opens_scan: bool,
    pub needs: &'static [&'static str],
}

impl Action {
    pub fn new(key: &'static str, label: &'static str, help: &'static str) -> Action {
        Action {
            key,
            label,
            help,
            when: Vec::new(),
            opens_scan: false,
            needs: &[],
        }
    }

    pub fn when(mut self, key: &'static str, any_of: &'static [&'static str]) -> Action {
        self.when.push(When { key, any_of });
        self
    }

    pub fn needs(mut self, keys: &'static [&'static str]) -> Action {
        self.needs = keys;
        self
    }

    pub fn missing(&self, spec: &ConfigSpec, values: &Values) -> Option<String> {
        self.needs.iter().find_map(|k| {
            let f = spec.get(k)?;
            let empty = values.get(*k).is_none_or(|v| v.trim().is_empty());
            (f.applies(values) && empty).then(|| format!("{} is needed first", f.label))
        })
    }

    pub fn opens_scan(mut self) -> Action {
        self.opens_scan = true;
        self
    }

    pub fn applies(&self, values: &Values) -> bool {
        all_hold(&self.when, values)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Discovery {
    pub label: &'static str,
    pub kind_label: &'static str,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConfigSpec {
    pub kind: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub icon: &'static str,
    pub sign_in: Vec<SignIn>,
    pub discovery: Option<Discovery>,
    pub listed: bool,
    pub libraries: bool,
    pub fields: Vec<Field>,
    pub require_any: Vec<Vec<&'static str>>,
    pub actions: Vec<Action>,
    pub url_secrets: bool,
}

impl ConfigSpec {
    pub fn new(
        kind: &'static str,
        title: &'static str,
        description: &'static str,
        icon: &'static str,
    ) -> ConfigSpec {
        ConfigSpec {
            kind,
            title,
            description,
            icon,
            sign_in: vec![SignIn::None],
            discovery: None,
            listed: true,
            libraries: false,
            fields: vec![
                Field::new("id", "Id", FieldKind::Text, Store::Id).help(
                    "Short name used in the config file. Leave empty to pick one from the name",
                ),
                Field::new("name", "Display name", FieldKind::Text, Store::Name)
                    .help("The name shown on Home and in Settings"),
                Field::new("enabled", "Enabled", FieldKind::Toggle, Store::Enabled)
                    .default("true")
                    .help("A disabled source stays configured but is left out of Home"),
            ],
            require_any: Vec::new(),
            actions: Vec::new(),
            url_secrets: false,
        }
    }

    pub fn url_secrets(mut self) -> ConfigSpec {
        self.url_secrets = true;
        self
    }

    pub fn field(mut self, f: Field) -> ConfigSpec {
        let at = self
            .fields
            .iter()
            .position(|x| x.store == Store::Enabled)
            .unwrap_or(self.fields.len());
        self.fields.insert(at, f);
        self
    }

    pub fn sign_in(mut self, styles: &[SignIn]) -> ConfigSpec {
        self.sign_in = styles.to_vec();
        self
    }

    pub fn discovery(mut self, label: &'static str, kind_label: &'static str) -> ConfigSpec {
        self.discovery = Some(Discovery { label, kind_label });
        self
    }

    pub fn unlisted(mut self) -> ConfigSpec {
        self.listed = false;
        self
    }

    pub fn with_libraries(mut self) -> ConfigSpec {
        self.libraries = true;
        self
    }

    pub fn require_any(mut self, keys: &[&'static str]) -> ConfigSpec {
        self.require_any.push(keys.to_vec());
        self
    }

    pub fn action(
        mut self,
        key: &'static str,
        label: &'static str,
        help: &'static str,
    ) -> ConfigSpec {
        self.actions.push(Action::new(key, label, help));
        self
    }

    pub fn with_action(mut self, action: Action) -> ConfigSpec {
        self.actions.push(action);
        self
    }

    pub fn has_scan(&self) -> bool {
        self.actions.iter().any(|a| a.opens_scan)
    }

    pub fn get(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|f| f.key == key)
    }

    pub fn has_style(&self, style: SignIn) -> bool {
        self.sign_in.contains(&style)
    }

    pub fn defaults(&self) -> Values {
        let mut v = Values::new();
        for f in &self.fields {
            v.insert(f.key.to_string(), f.default.to_string());
        }
        v.insert("name".into(), self.title.to_string());
        v
    }

    pub fn reset(&self, values: &mut Values) {
        for f in &self.fields {
            if f.resets() {
                values.insert(f.key.to_string(), f.default.to_string());
            }
        }
    }

    pub fn validate(
        &self,
        values: &Values,
        existing_ids: &[String],
        editing: bool,
    ) -> Vec<(String, String)> {
        let mut errors = Vec::new();
        for f in &self.fields {
            if !f.applies(values) {
                continue;
            }
            let raw = values.get(f.key).map(String::as_str).unwrap_or("");
            match f.store {
                Store::Transient | Store::Credential => continue,
                Store::Id => {
                    if !editing && let Err(e) = check_id(raw, existing_ids) {
                        errors.push((f.key.to_string(), e));
                    }
                }
                _ => {
                    if let Err(e) = f.normalise(raw) {
                        errors.push((f.key.to_string(), e));
                    }
                }
            }
        }
        for group in &self.require_any {
            let any = group.iter().any(|k| {
                values
                    .get(*k)
                    .map(|v| !v.trim().is_empty())
                    .unwrap_or(false)
            });
            if !any && let Some(first) = group.first() {
                let names: Vec<&str> = group
                    .iter()
                    .filter_map(|k| self.get(k).map(|f| f.label))
                    .collect();
                errors.push((
                    first.to_string(),
                    format!("Fill in one of: {}", names.join(", ")),
                ));
            }
        }
        errors
    }
}

pub fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn check_id(text: &str, existing: &[String]) -> Result<(), String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(());
    }
    if t.contains(':') || t.contains(char::is_whitespace) || t.contains('/') {
        return Err("Use letters, digits and dashes only".into());
    }
    if existing.iter().any(|e| e == t) {
        return Err("Another source already uses that id".into());
    }
    Ok(())
}

pub fn auto_id(name: &str, kind: &str, existing: &[String]) -> String {
    let mut base = slug(name);
    if base.is_empty() {
        base = kind.to_string();
    }
    if !existing.contains(&base) {
        return base;
    }
    let mut n = 2;
    loop {
        let id = format!("{base}-{n}");
        if !existing.contains(&id) {
            return id;
        }
        n += 1;
    }
}

const REFUSED_KEYS: [&str; 6] = [
    "password",
    "token",
    "api_key",
    "apikey",
    "secret",
    "access_token",
];

pub fn problems(spec: &ConfigSpec) -> Vec<String> {
    let mut out = Vec::new();
    let kind = spec.kind;
    if spec.title.trim().is_empty() || spec.description.trim().is_empty() {
        out.push(format!("{kind}: title and description are needed"));
    }
    if spec.icon.trim().is_empty() {
        out.push(format!("{kind}: icon key is needed"));
    }
    for key in ["id", "name", "enabled"] {
        if spec.get(key).is_none() {
            out.push(format!("{kind}: common field {key} is missing"));
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for f in &spec.fields {
        if seen.contains(&f.key) {
            out.push(format!("{kind}.{}: key used twice", f.key));
        }
        seen.push(f.key);
        if f.label.trim().is_empty() {
            out.push(format!("{kind}.{}: label is empty", f.key));
        }
        if f.help.trim().is_empty() {
            out.push(format!("{kind}.{}: help is empty", f.key));
        }
        if f.is_secret() && f.persisted_in_toml() {
            out.push(format!(
                "{kind}.{}: a secret field is written to providers.toml",
                f.key
            ));
        }
        if f.store == Store::Credential && !f.is_secret() {
            out.push(format!(
                "{kind}.{}: only a secret field may use the credential store",
                f.key
            ));
        }
        if f.is_secret() && !f.default.is_empty() {
            out.push(format!("{kind}.{}: a secret has no default", f.key));
        }
        if f.kind == FieldKind::Choice {
            if f.choices.is_empty() {
                out.push(format!("{kind}.{}: a choice needs choices", f.key));
            }
            if !f.default.is_empty() && !f.choices.iter().any(|(v, _)| *v == f.default) {
                out.push(format!(
                    "{kind}.{}: the default is not one of the choices",
                    f.key
                ));
            }
        }
        if f.store == Store::Option && REFUSED_KEYS.contains(&f.key) {
            out.push(format!(
                "{kind}.{}: the config parser refuses this key",
                f.key
            ));
        }
    }
    if spec.has_style(SignIn::Token) && !spec.fields.iter().any(|f| f.store == Store::Credential) {
        out.push(format!("{kind}: token sign in needs a credential field"));
    }
    if spec.sign_in.iter().any(|s| *s != SignIn::None)
        && !spec.fields.iter().any(|f| f.store == Store::Credential)
    {
        out.push(format!("{kind}: sign in needs a credential field"));
    }
    if spec.has_style(SignIn::UserPassword)
        && (spec.get("username").is_none() || spec.get("password").is_none())
    {
        out.push(format!(
            "{kind}: password sign in needs username and password fields"
        ));
    }
    for group in &spec.require_any {
        for k in group {
            if spec.get(k).is_none() {
                out.push(format!("{kind}: require_any names unknown field {k}"));
            }
        }
    }
    out
}
