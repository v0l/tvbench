const INDEX: &[u8] = include_bytes!("../web/dist/index.html");
const SCRIPT: &[u8] = include_bytes!("../web/dist/assets/app.js");
const STYLE: &[u8] = include_bytes!("../web/dist/assets/app.css");

pub fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX)),
        "/assets/app.js" => Some(("text/javascript; charset=utf-8", SCRIPT)),
        "/assets/app.css" => Some(("text/css; charset=utf-8", STYLE)),
        _ => None,
    }
}
