//! Materialize embedded plugins within the assistant process's lifetime.

use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf, is_separator};

use tempfile::{Builder, TempDir};

use super::EmbeddedPlugin;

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

fn materialize(prefix: &str, files: &[(&str, &str)]) -> io::Result<TempDir> {
    let mut builder = Builder::new();
    builder.prefix(prefix);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir()?;
    for (relative, content) in files {
        if relative.is_empty()
            || Path::new(relative).components().any(|part| !matches!(part, Component::Normal(_)))
            || relative.split(is_separator).any(|part| part == ".")
        {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "plugin file path must be relative"));
        }
        let path = dir.path().join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
    Ok(dir)
}

pub(super) fn prepare(embedded: &[EmbeddedPlugin], app_plugins: Vec<PathBuf>) -> io::Result<(Vec<TempDir>, Vec<PathBuf>)> {
    let mut dirs = vec![materialize("studio-design-", FILES)?];
    for plugin in embedded {
        dirs.push(materialize(plugin.prefix, plugin.files)?);
    }
    let mut folders: Vec<_> = dirs.iter().map(|dir| dir.path().to_owned()).collect();
    folders.extend(app_plugins);
    Ok((dirs, folders))
}

#[cfg(test)]
mod tests {
    use super::{EmbeddedPlugin, io, prepare};

    #[test]
    fn rejects_unsafe_file_paths() {
        for files in [&[("../escape", "")], &[("/abs/path", "")], &[("", "")], &[(".", "")], &[("skills/./SKILL.md", "")]] {
            let plugin = EmbeddedPlugin { prefix: "invalid-plugin-", files };
            let error = prepare(&[plugin], Vec::new()).expect_err("invalid embedded path");
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput, "{files:?}");
        }
    }
}
