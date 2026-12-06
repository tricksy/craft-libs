//! Materialize the embedded design plugin within the assistant process's lifetime.

use std::fs;
use std::io;
use std::path::PathBuf;

use tempfile::{Builder, TempDir};

const FILES: &[(&str, &str)] = &[
    (".claude-plugin/plugin.json", include_str!("../../plugin/.claude-plugin/plugin.json")),
    ("README.md", include_str!("../../plugin/README.md")),
    ("agents/design-planner.md", include_str!("../../plugin/agents/design-planner.md")),
    ("skills/art-direction/SKILL.md", include_str!("../../plugin/skills/art-direction/SKILL.md")),
    ("skills/copywriting/SKILL.md", include_str!("../../plugin/skills/copywriting/SKILL.md")),
    ("skills/design-check/SKILL.md", include_str!("../../plugin/skills/design-check/SKILL.md")),
    ("skills/design-interview/SKILL.md", include_str!("../../plugin/skills/design-interview/SKILL.md")),
    ("skills/learn/SKILL.md", include_str!("../../plugin/skills/learn/SKILL.md")),
    ("skills/visual-design/SKILL.md", include_str!("../../plugin/skills/visual-design/SKILL.md")),
];

pub(super) fn prepare(mut app_plugins: Vec<PathBuf>) -> io::Result<(TempDir, Vec<PathBuf>)> {
    let mut builder = Builder::new();
    builder.prefix("studio-design-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let shared = builder.tempdir()?;
    for (relative, content) in FILES {
        let path = shared.path().join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
    app_plugins.insert(0, shared.path().to_owned());
    Ok((shared, app_plugins))
}
