use std::path::Path;

use glass_bench_core::focus::Key;
use serde::{Deserialize, Serialize};

pub const KEY_GAP_SECS: f32 = 0.25;
pub const BUILT_IN: [(&str, &str); 4] = [
    ("menus", include_str!("../../../../dist/bench/menus.toml")),
    ("player", include_str!("../../../../dist/bench/player.toml")),
    ("both", include_str!("../../../../dist/bench/both.toml")),
    (
        "conformance",
        include_str!("../../../../dist/bench/conformance.toml"),
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Idle,
    Keys,
    Tab,
    Play,
    Info,
    Seek,
    Include,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    #[serde(rename = "do")]
    pub action: Action,
    pub label: Option<String>,
    pub secs: Option<f32>,
    #[serde(default)]
    pub keys: Vec<String>,
    pub repeat: Option<u32>,
    pub tab: Option<usize>,
    pub include: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub name: String,
    #[serde(default)]
    pub needs_item: bool,
    #[serde(default, rename = "step")]
    pub steps: Vec<Step>,
}

impl Scenario {
    pub fn scripted_secs(&self) -> f64 {
        self.steps
            .iter()
            .map(|s| match s.action {
                Action::Keys => s.key_presses().len() as f64 * KEY_GAP_SECS as f64,
                Action::Tab | Action::Seek => super::run::SETTLE_SECS,
                _ => s.secs.unwrap_or(1.0) as f64,
            })
            .sum()
    }
}

#[derive(Debug, PartialEq)]
pub enum ScenarioError {
    Parse(String),
    Invalid(String),
    Unknown(String),
}

impl std::fmt::Display for ScenarioError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ScenarioError::Parse(e) => write!(f, "scenario file is not valid: {e}"),
            ScenarioError::Invalid(e) => write!(f, "scenario step is not valid: {e}"),
            ScenarioError::Unknown(n) => write!(f, "no scenario named {n}"),
        }
    }
}

impl std::error::Error for ScenarioError {}

pub fn parse_key(name: &str) -> Option<Key> {
    match name {
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "select" => Some(Key::Select),
        "back" => Some(Key::Back),
        _ => None,
    }
}

impl Step {
    pub fn key_presses(&self) -> Vec<Key> {
        let once: Vec<Key> = self.keys.iter().filter_map(|k| parse_key(k)).collect();
        let mut out = Vec::new();
        for _ in 0..self.repeat.unwrap_or(1).max(1) {
            out.extend(once.iter().copied());
        }
        out
    }

    pub fn name(&self) -> String {
        self.label.clone().unwrap_or_else(|| match self.action {
            Action::Idle => "idle".into(),
            Action::Keys => "keys".into(),
            Action::Tab => "tab".into(),
            Action::Play => "play".into(),
            Action::Info => "info".into(),
            Action::Seek => "seek".into(),
            Action::Include => "include".into(),
        })
    }

    fn check(&self) -> Result<(), ScenarioError> {
        let bad = |why: &str| Err(ScenarioError::Invalid(format!("{}: {why}", self.name())));
        match self.action {
            Action::Idle => Ok(()),
            Action::Keys => {
                if self.keys.is_empty() {
                    return bad("keys needs a list of keys");
                }
                match self.keys.iter().find(|k| parse_key(k).is_none()) {
                    Some(k) => bad(&format!("{k} is not a key")),
                    None => Ok(()),
                }
            }
            Action::Tab if self.tab.is_none() => bad("tab needs a tab index"),
            Action::Seek if self.secs.is_none() => bad("seek needs secs as the jump"),
            Action::Include if self.include.is_none() => bad("include needs a scenario name"),
            Action::Play | Action::Info | Action::Tab | Action::Seek | Action::Include => Ok(()),
        }
    }
}

pub fn parse(text: &str) -> Result<Scenario, ScenarioError> {
    let s: Scenario = toml::from_str(text).map_err(|e| ScenarioError::Parse(e.to_string()))?;
    for step in &s.steps {
        step.check()?;
    }
    Ok(s)
}

fn raw(name: &str, dir: Option<&Path>) -> Result<Scenario, ScenarioError> {
    if let Some(dir) = dir
        && let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.toml")))
    {
        return parse(&text);
    }
    match BUILT_IN.iter().find(|(n, _)| *n == name) {
        Some((_, text)) => parse(text),
        None => Err(ScenarioError::Unknown(name.to_string())),
    }
}

pub fn load(name: &str, dir: Option<&Path>) -> Result<Scenario, ScenarioError> {
    expand(raw(name, dir)?, dir, 0)
}

fn expand(s: Scenario, dir: Option<&Path>, depth: u32) -> Result<Scenario, ScenarioError> {
    if depth > 4 {
        return Err(ScenarioError::Invalid("includes nest too deep".into()));
    }
    let mut out = Scenario {
        name: s.name,
        needs_item: s.needs_item,
        steps: Vec::new(),
    };
    for step in s.steps {
        if step.action != Action::Include {
            out.steps.push(step);
            continue;
        }
        let name = step.include.clone().unwrap_or_default();
        let inner = expand(raw(&name, dir)?, dir, depth + 1)?;
        out.needs_item |= inner.needs_item;
        out.steps.extend(inner.steps);
    }
    Ok(out)
}

pub fn names(dir: Option<&Path>) -> Vec<String> {
    let mut out: Vec<String> = BUILT_IN.iter().map(|(n, _)| n.to_string()).collect();
    if let Some(dir) = dir
        && let Ok(rd) = std::fs::read_dir(dir)
    {
        for e in rd.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("toml")
                && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
                && !out.iter().any(|n| n == stem)
            {
                out.push(stem.to_string());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_scenarios_parse_and_have_steps() {
        for (name, _) in BUILT_IN {
            let s = load(name, None).unwrap();
            assert_eq!(s.name, name);
            assert!(!s.steps.is_empty(), "{name}");
        }
    }

    #[test]
    fn menus_cover_the_scripted_screens() {
        let s = load("menus", None).unwrap();
        let labels: Vec<String> = s.steps.iter().map(|x| x.name()).collect();
        for want in ["home_idle", "details", "settings", "search_typing"] {
            assert!(labels.iter().any(|l| l == want), "missing {want}");
        }
        assert!(!s.needs_item);
        let idle = &s.steps[0];
        assert_eq!(idle.action, Action::Idle);
        assert_eq!(idle.secs, Some(5.0));
    }

    #[test]
    fn player_needs_an_item_and_both_is_menus_then_player() {
        assert!(load("player", None).unwrap().needs_item);
        let menus = load("menus", None).unwrap();
        let player = load("player", None).unwrap();
        let both = load("both", None).unwrap();
        assert!(both.needs_item);
        assert_eq!(both.steps.len(), menus.steps.len() + player.steps.len());
        assert_eq!(both.steps[0], menus.steps[0]);
    }

    #[test]
    fn a_bad_key_or_missing_field_is_refused_with_the_step_name() {
        let e = parse("name='x'\n[[step]]\ndo='keys'\nlabel='k'\nkeys=['sideways']\n").unwrap_err();
        assert!(e.to_string().contains("sideways"), "{e}");
        let e = parse("name='x'\n[[step]]\ndo='tab'\nlabel='t'\n").unwrap_err();
        assert!(e.to_string().contains("tab index"), "{e}");
        assert!(matches!(parse("name=1"), Err(ScenarioError::Parse(_))));
    }

    #[test]
    fn key_steps_repeat_the_whole_sequence() {
        let s = parse("name='x'\n[[step]]\ndo='keys'\nkeys=['down','select']\nrepeat=3\n").unwrap();
        let keys = s.steps[0].key_presses();
        assert_eq!(keys.len(), 6);
        assert_eq!(keys[0], Key::Down);
        assert_eq!(keys[1], Key::Select);
    }

    #[test]
    fn a_scenario_dir_overrides_the_built_in_and_adds_names() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("menus.toml"),
            "name='menus'\n[[step]]\ndo='idle'\nsecs=1.0\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join("mine.toml"),
            "name='mine'\n[[step]]\ndo='idle'\nsecs=2.0\n",
        )
        .unwrap();
        let s = load("menus", Some(dir.path())).unwrap();
        assert_eq!(s.steps.len(), 1);
        assert!(names(Some(dir.path())).contains(&"mine".to_string()));
        assert_eq!(
            load("nothing", None).unwrap_err(),
            ScenarioError::Unknown("nothing".into())
        );
    }
}
