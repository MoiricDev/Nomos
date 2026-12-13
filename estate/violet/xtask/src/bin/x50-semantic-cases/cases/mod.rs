#[derive(Clone, Copy)]
pub struct Row {
    pub id: &'static str,
    pub key: &'static str,
    pub old: &'static str,
    pub new: &'static str,
    pub prose: &'static str,
    pub paraphrase: &'static str,
    pub changed: &'static str,
    pub answer: &'static str,
    pub changed_answer: &'static str,
}

mod clarification;
mod correction;
mod prose;
mod recall;

pub use clarification::ROWS as CLARIFY;
pub use correction::ROWS as CORRECTION;
pub use prose::ROWS as PROSE;
pub use recall::ROWS as RECALL;
