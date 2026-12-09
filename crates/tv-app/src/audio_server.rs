use std::process::Command;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SinkInfo {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerState {
    pub sinks: Vec<SinkInfo>,
    pub default_sink: Option<String>,
}

impl ServerState {
    pub fn default_description(&self) -> Option<String> {
        let name = self.default_sink.as_ref()?;
        self.sinks
            .iter()
            .find(|s| &s.name == name)
            .map(|s| s.description.clone())
    }

    pub fn description_of(&self, name: &str) -> Option<String> {
        self.sinks
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.description.clone())
    }
}

pub fn parse_pw_dump(json: &str) -> ServerState {
    let Ok(serde_json::Value::Array(objects)) = serde_json::from_str::<serde_json::Value>(json)
    else {
        return ServerState::default();
    };
    let mut state = ServerState::default();
    for o in &objects {
        let props = &o["info"]["props"];
        if props["media.class"] == "Audio/Sink"
            && let Some(name) = props["node.name"].as_str()
        {
            let description = props["node.description"]
                .as_str()
                .or_else(|| props["node.nick"].as_str())
                .unwrap_or(name)
                .to_string();
            state.sinks.push(SinkInfo {
                name: name.to_string(),
                description,
            });
        }
        if let Some(entries) = o["metadata"].as_array() {
            for e in entries {
                if e["key"] == "default.audio.sink"
                    && let Some(n) = e["value"]["name"].as_str()
                {
                    state.default_sink = Some(n.to_string());
                }
            }
        }
    }
    state
}

pub trait SoundServer: Send + Sync {
    fn state(&self) -> ServerState;
}

pub struct PwDump;

impl SoundServer for PwDump {
    fn state(&self) -> ServerState {
        let out = Command::new("pw-dump").output();
        match out {
            Ok(o) if o.status.success() => parse_pw_dump(&String::from_utf8_lossy(&o.stdout)),
            _ => ServerState::default(),
        }
    }
}

#[derive(Default)]
pub struct FakeServer {
    state: std::sync::Mutex<ServerState>,
}

impl FakeServer {
    pub fn new(state: ServerState) -> FakeServer {
        FakeServer {
            state: std::sync::Mutex::new(state),
        }
    }
}

impl SoundServer for FakeServer {
    fn state(&self) -> ServerState {
        self.state.lock().unwrap().clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DUMP: &str = r#"[
      {"id":35,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Audio/Sink","node.name":"alsa_output.usb","node.description":"Focusrite Scarlett 2i2"}}},
      {"id":72,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Audio/Sink","node.name":"alsa_output.hdmi","node.nick":"HDMI"}}},
      {"id":46,"type":"PipeWire:Interface:Node","info":{"props":{"media.class":"Audio/Source","node.name":"mic"}}},
      {"id":9,"type":"PipeWire:Interface:Metadata","metadata":[{"subject":0,"key":"default.audio.sink","type":"Spa:String:JSON","value":{"name":"alsa_output.usb"}}]}
    ]"#;

    #[test]
    fn pw_dump_lists_sinks_with_names_and_the_default() {
        let s = parse_pw_dump(DUMP);
        assert_eq!(s.sinks.len(), 2);
        assert_eq!(s.default_description().as_deref(), Some("Focusrite Scarlett 2i2"));
        assert_eq!(s.description_of("alsa_output.hdmi").as_deref(), Some("HDMI"));
        assert_eq!(parse_pw_dump("not json"), ServerState::default());
    }
}
