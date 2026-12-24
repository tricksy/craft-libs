/// Preferences used by the conversation pane. The host owns their persistence.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssistantSettings {
    pub model: ModelChoice,
    pub confirmation: ConfirmationPolicy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmationPolicy {
    Never,
    Less,
    #[default]
    Default,
    Major,
    Always,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelChoice {
    #[default]
    Auto,
    Haiku,
    Sonnet,
    Opus,
}

impl ModelChoice {
    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Haiku => "haiku",
            Self::Sonnet => "sonnet",
            Self::Opus => "opus",
        }
    }
}
