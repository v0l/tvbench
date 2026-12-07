#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Autoboot {
    pub default: u32,
    pub tryboot: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Missing(&'static str),
    Number(String),
}

impl Autoboot {
    pub fn parse(text: &str) -> Result<Autoboot, ParseError> {
        let mut section = "";
        let mut default = None;
        let mut tryboot = None;
        for line in text.lines().map(str::trim) {
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = match name {
                    "all" => "all",
                    "tryboot" => "tryboot",
                    _ => "other",
                };
                continue;
            }
            let Some(value) = line.strip_prefix("boot_partition=") else {
                continue;
            };
            let n: u32 = value
                .trim()
                .parse()
                .map_err(|_| ParseError::Number(value.to_string()))?;
            match section {
                "all" => default = Some(n),
                "tryboot" => tryboot = Some(n),
                _ => {}
            }
        }
        Ok(Autoboot {
            default: default.ok_or(ParseError::Missing("[all] boot_partition"))?,
            tryboot: tryboot.ok_or(ParseError::Missing("[tryboot] boot_partition"))?,
        })
    }

    pub fn render(&self) -> String {
        format!(
            "[all]\ntryboot_a_b=1\nboot_partition={}\n[tryboot]\nboot_partition={}\n",
            self.default, self.tryboot
        )
    }

    pub fn swapped(&self) -> Autoboot {
        Autoboot {
            default: self.tryboot,
            tryboot: self.default,
        }
    }
}
