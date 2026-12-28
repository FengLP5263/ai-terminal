//! Per-block edits for the combined HEAD-to-worktree view. Patch text comes
//! only from Git, never from the formatted (and possibly truncated) UI rows.
use super::{GitError, Runner};
use serde::{Deserialize, Serialize};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BlockAction {
    Stage,
    Unstage,
    Restore,
}

#[derive(Debug, Serialize)]
pub struct Block {
    pub id: usize,
    pub old_start: usize,
    pub old_count: usize,
    pub new_start: usize,
    pub new_count: usize,
    pub index_action: Option<BlockAction>,
}

#[derive(Debug)]
pub struct Changes {
    pub revision: String,
    pub blocks: Vec<Block>,
    pub new_file: bool,
    root: std::path::PathBuf,
    work: String,
    staged: String,
    unstaged: Option<String>,
}

struct Span<'a> {
    start: [usize; 2],
    count: [usize; 2],
    text: &'a str,
}

struct Diff<'a> {
    header: &'a str,
    body: &'a str,
    spans: Vec<Span<'a>>,
    totals: [usize; 2],
}

fn invalid() -> GitError {
    GitError::Command("The file or index changed, or the block is not independently applicable. Refresh the diff.".into())
}

impl<'a> Diff<'a> {
    // The reader requests a full file of context and refuses truncated patches.
    fn parse(text: &'a str) -> Result<Self, GitError> {
        let (header, body) = if text.is_empty() {
            ("", "")
        } else {
            let (header, hunk) = text.split_once("\n@@ ").ok_or_else(invalid)?;
            if header.contains(" 120000")
                || header.contains(" 160000")
                || header.contains("\nold mode ")
            {
                return Err(invalid());
            }
            let (range, body) = hunk.split_once('\n').ok_or_else(invalid)?;
            if !range.starts_with("-1,") && !range.starts_with("-1 ") && !range.starts_with("-0,0 ")
            {
                return Err(invalid());
            }
            (header, body)
        };
        let mut spans = Vec::new();
        let mut totals = [0, 0];
        let mut run = None;
        let mut offset = 0;
        for line in body.split_inclusive('\n') {
            match line.as_bytes()[0] {
                b' ' => {
                    if let Some((start, pos)) = run.take() {
                        spans.push(Span {
                            start,
                            count: [totals[0] - start[0], totals[1] - start[1]],
                            text: &body[pos..offset],
                        });
                    }
                    totals[0] += 1;
                    totals[1] += 1;
                }
                b'-' | b'+' => {
                    run.get_or_insert((totals, offset));
                    totals[usize::from(line.starts_with('+'))] += 1;
                }
                b'\\' => {}
                _ => return Err(invalid()),
            }
            offset += line.len();
        }
        if let Some((start, pos)) = run {
            spans.push(Span {
                start,
                count: [totals[0] - start[0], totals[1] - start[1]],
                text: &body[pos..],
            });
        }
        Ok(Self {
            header,
            body,
            spans,
            totals,
        })
    }

    fn matching(&self, block: &Span<'_>, side: usize) -> Option<&Span<'a>> {
        let i = self
            .spans
            .binary_search_by_key(&block.start[side], |s| s.start[side])
            .ok()?;
        self.spans.get(i).filter(|s| s.text == block.text)
    }

    // Keep every unselected line on the target side as context. This prevents
    // an offset search from editing the wrong occurrence of repeated lines.
    fn patch(&self, block: &Span<'_>, reverse: bool) -> String {
        let base = usize::from(reverse);
        let context = self.totals[base] - block.count[base];
        let range = |n| {
            if n == 0 {
                "0,0".into()
            } else {
                format!("1,{n}")
            }
        };
        let mut out = format!(
            "{}\n@@ -{} +{} @@\n",
            self.header,
            range(context + block.count[0]),
            range(context + block.count[1])
        );
        let mut pos = [0, 0];
        let mut keep = true;
        for line in self.body.split_inclusive('\n') {
            match line.as_bytes()[0] {
                b' ' => {
                    pos[0] += 1;
                    pos[1] += 1;
                    keep = true;
                }
                b'-' | b'+' => {
                    let side = usize::from(line.starts_with('+'));
                    let selected = (block.start[side]..block.start[side] + block.count[side])
                        .contains(&pos[side]);
                    pos[side] += 1;
                    keep = selected || side == base;
                    if keep && !selected {
                        out.push(' ');
                        out.push_str(&line[1..]);
                        continue;
                    }
                }
                _ => {}
            }
            if keep {
                out.push_str(line);
            }
        }
        out
    }
}

pub(super) fn diff(r: &Runner, root: &Path, path: &str, source: &str) -> Result<Vec<u8>, GitError> {
    let literal = format!(":(literal){path}");
    let mut args = vec![
        "diff",
        "--no-ext-diff",
        "--no-textconv",
        "--no-color",
        "--no-relative",
        "--output-indicator-new=+",
        "--output-indicator-old=-",
        "--output-indicator-context= ",
        "--no-renames",
        "--ignore-submodules=all",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--unified=20000",
    ];
    if source == "--no-index" {
        args.extend(["--no-index", "--", "/dev/null", path]);
        let out = r.run(root, &args, None)?;
        // --no-index returns 1 for differences and can also emit core.autocrlf warnings.
        if out.code == Some(1) && out.data.starts_with(b"diff --git ") {
            return Ok(out.data);
        }
        return Err(invalid());
    }
    if !source.is_empty() {
        args.push(source);
    }
    args.extend(["--", &literal]);
    r.checked(root, &args)
}

impl Changes {
    pub(super) fn read(
        r: &Runner,
        root: &Path,
        path: &str,
        head: &[u8],
        work: Vec<u8>,
    ) -> Result<Self, GitError> {
        let work = String::from_utf8(work).map_err(|_| GitError::InvalidUtf8)?;
        let combined = Diff::parse(&work)?;
        let literal = format!(":(literal){path}");
        let index = r.checked(root, &["ls-files", "--stage", "-z", "--", &literal])?;
        if !index.is_empty() && !(index.starts_with(b"100644 ") || index.starts_with(b"100755 "))
            || index.iter().filter(|&&b| b == 0).count() > 1
            || index
                .windows(3)
                .any(|w| matches!(w, b" 1\t" | b" 2\t" | b" 3\t"))
        {
            return Err(invalid());
        }
        let attrs = r.checked(
            root,
            &[
                "check-attr",
                "-z",
                "filter",
                "working-tree-encoding",
                "--",
                path,
            ],
        )?;
        if attrs
            .split(|&b| b == 0)
            .skip(2)
            .step_by(3)
            .any(|x| !matches!(x, b"unspecified" | b"unset"))
        {
            return Err(invalid());
        }
        let staged = String::from_utf8(diff(r, root, path, "--cached")?)
            .map_err(|_| GitError::InvalidUtf8)?;
        let cached = Diff::parse(&staged)?;
        let unstaged = if staged.is_empty() {
            None
        } else {
            Some(String::from_utf8(diff(r, root, path, "")?).map_err(|_| GitError::InvalidUtf8)?)
        };
        let pending = Diff::parse(unstaged.as_deref().unwrap_or(&work))?;
        let mut hash = DefaultHasher::new();
        (root, path, head, &index, &work, &staged, &unstaged).hash(&mut hash);
        let blocks = combined
            .spans
            .iter()
            .enumerate()
            .map(|(i, span)| {
                let index_action = if cached.matching(span, 0).is_some() {
                    Some(BlockAction::Unstage)
                } else if pending.matching(span, 1).is_some() {
                    Some(BlockAction::Stage)
                } else {
                    None
                };
                Block {
                    id: i + 1,
                    old_start: span.start[0] + 1,
                    old_count: span.count[0],
                    new_start: span.start[1] + 1,
                    new_count: span.count[1],
                    index_action,
                }
            })
            .collect();
        Ok(Self {
            revision: format!("{:016x}", hash.finish()),
            blocks,
            new_file: combined.header.contains("\nnew file mode "),
            root: root.to_owned(),
            work,
            staged,
            unstaged,
        })
    }

    pub fn validate(&self, revision: &str, id: usize, action: BlockAction) -> Result<(), GitError> {
        let b = self
            .blocks
            .get(id.checked_sub(1).ok_or_else(invalid)?)
            .ok_or_else(invalid)?;
        if self.revision != revision
            || (action != BlockAction::Restore && Some(action) != b.index_action)
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn patch(&self, id: usize, action: BlockAction) -> Result<String, GitError> {
        let work = Diff::parse(&self.work)?;
        let block = &work.spans[id - 1];
        if action == BlockAction::Restore {
            return Ok(work.patch(block, true));
        }
        let reverse = action == BlockAction::Unstage;
        let target = Diff::parse(if reverse {
            &self.staged
        } else {
            self.unstaged.as_deref().unwrap_or(&self.work)
        })?;
        let selected = target
            .matching(block, usize::from(!reverse))
            .ok_or_else(invalid)?;
        Ok(target.patch(selected, reverse))
    }
}

pub fn apply_block(
    root: &Path,
    path: &str,
    revision: &str,
    id: usize,
    action: BlockAction,
) -> Result<(), GitError> {
    let current = super::read_worktree_patch(root, path)?;
    let changes = current.changes.as_ref().ok_or_else(invalid)?;
    changes.validate(revision, id, action)?;
    let patch = changes.patch(id, action)?;
    let root = &changes.root;
    let r = Runner::new()?.without_filters(root)?;
    let mut args = vec!["apply", "--whitespace=nowarn"];
    if action != BlockAction::Restore {
        args.push("--cached");
    }
    if action != BlockAction::Stage {
        args.push("--reverse");
    }
    let result = r.run(root, &args, Some(patch.as_bytes()))?;
    if !result.success {
        return Err(GitError::Command(
            String::from_utf8_lossy(&result.error).trim().to_owned(),
        ));
    }
    Ok(())
}
