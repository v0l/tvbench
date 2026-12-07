use tvbench_flash::device::{
    Node, Policy, Reason, Verdict, human, judge, parse_listing, read_listing, read_zpool_members,
};

#[derive(Debug, Clone)]
pub struct Candidate {
    pub path: String,
    pub title: String,
    pub size_bytes: u64,
    pub refused: Vec<String>,
}

impl Candidate {
    pub fn allowed(&self) -> bool {
        self.refused.is_empty()
    }

    fn from_node(node: &Node, policy: &Policy) -> Candidate {
        let refused = match judge(node, policy) {
            Verdict::Allowed => Vec::new(),
            Verdict::Rejected(reasons) => reasons.iter().map(Reason::to_string).collect(),
        };
        let model = node.model.as_deref().unwrap_or("").trim();
        let model = if model.is_empty() {
            "removable disk"
        } else {
            model
        };
        Candidate {
            path: node.dev_path(),
            title: format!("{} {} {}", node.dev_path(), human(node.size_bytes()), model),
            size_bytes: node.size_bytes(),
            refused,
        }
    }
}

pub fn candidates(listing: &[Node], policy: &Policy) -> Vec<Candidate> {
    let mut out: Vec<Candidate> = listing
        .iter()
        .filter(|node| node.kind == "disk")
        .map(|node| Candidate::from_node(node, policy))
        .collect();
    out.sort_by(|a, b| {
        b.allowed()
            .cmp(&a.allowed())
            .then_with(|| a.path.cmp(&b.path))
    });
    out
}

pub fn candidates_from_json(json: &str, policy: &Policy) -> Result<Vec<Candidate>, String> {
    Ok(candidates(&parse_listing(json)?, policy))
}

pub fn scan() -> Result<Vec<Candidate>, String> {
    let policy = Policy {
        zpool_members: read_zpool_members(),
        ..Policy::default()
    };
    Ok(candidates(&read_listing()?, &policy))
}
