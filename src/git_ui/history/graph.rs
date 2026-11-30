use crate::{chrome, git::Commit};
use egui::{Color32, Painter, Rect, Stroke, epaint::CubicBezierShape, pos2};
use std::collections::HashSet;

const MAX_LANES: usize = 4;
const LANE_SPACING: f32 = 12.0;

pub(super) struct Layout {
    pub(super) nodes: Vec<Node>,
    last_lane: usize,
}

pub(super) struct Node {
    lane: usize,
    incoming: bool,
    merge: bool,
    through: [bool; MAX_LANES],
    outgoing: [bool; MAX_LANES],
}

impl Layout {
    pub(super) fn new(commits: &[Commit]) -> Self {
        let mut remaining: HashSet<_> = commits.iter().map(|commit| commit.id.as_str()).collect();
        let mut active = [None; MAX_LANES];
        let mut nodes = Vec::with_capacity(commits.len());
        let mut last_lane = 0;

        for commit in commits {
            let current = Some(commit.id.as_str());
            remaining.remove(commit.id.as_str());
            let incoming = active.iter().position(|target| *target == current);
            let lane = incoming
                .or_else(|| active.iter().position(Option::is_none))
                // Dense merges keep the subject visible in the narrow workbench.
                .unwrap_or(MAX_LANES);
            if let Some(index) = incoming {
                active[index] = None;
            }
            let through = active.map(|target| target.is_some());
            let mut outgoing = [false; MAX_LANES];
            for (index, parent) in commit.parents.iter().map(String::as_str).enumerate() {
                if !remaining.contains(parent) {
                    continue;
                }
                let target = active
                    .iter()
                    .position(|value| *value == Some(parent))
                    .or_else(|| {
                        if index == 0 && lane < MAX_LANES {
                            Some(lane)
                        } else {
                            active.iter().position(Option::is_none)
                        }
                    });
                if let Some(target) = target {
                    active[target] = Some(parent);
                    outgoing[target] = true;
                    last_lane = last_lane.max(target);
                }
            }
            last_lane = last_lane.max(lane);
            nodes.push(Node {
                lane,
                incoming: incoming.is_some(),
                merge: commit.parents.len() > 1,
                through,
                outgoing,
            });
        }
        Self { nodes, last_lane }
    }

    pub(super) fn indent(&self) -> f32 {
        25.0 + self.last_lane as f32 * LANE_SPACING
    }
}

impl Node {
    pub(super) fn paint(
        &self,
        painter: &Painter,
        row: Rect,
        content_bottom: f32,
        spacing: f32,
        selected: bool,
        background: Color32,
    ) {
        let top = row.top() - spacing * 0.5;
        let bottom = content_bottom + spacing * 0.5;
        let bend = row.bottom() + spacing * 0.5;
        let x = |lane| row.left() + 8.0 + lane as f32 * LANE_SPACING;
        let center = pos2(x(self.lane), row.center().y);
        let accent = chrome::COMPLETED;
        let line = Stroke::new(1.25, accent);

        if self.incoming {
            painter.line_segment([pos2(center.x, top), center], line);
        }
        for index in 0..MAX_LANES {
            let track = x(index);
            if self.through[index] {
                painter.line_segment([pos2(track, top), pos2(track, bottom)], line);
            }
            if self.outgoing[index] {
                if index == self.lane {
                    painter.line_segment([center, pos2(track, bottom)], line);
                } else {
                    let depth = bend - center.y;
                    painter.add(CubicBezierShape::from_points_stroke(
                        [
                            center,
                            pos2(center.x, center.y + depth * 0.6),
                            pos2(track, bend - depth * 0.4),
                            pos2(track, bend),
                        ],
                        false,
                        Color32::TRANSPARENT,
                        line,
                    ));
                    if !self.through[index] && bottom > bend {
                        painter.line_segment([pos2(track, bend), pos2(track, bottom)], line);
                    }
                }
            }
        }

        if self.merge || selected {
            let radius = if selected { 5.0 } else { 4.5 };
            painter.circle(center, radius, background, Stroke::new(1.5, accent));
            if self.merge && selected {
                painter.circle_filled(center, 1.55, accent);
            }
        } else {
            painter.circle_filled(center, 3.4, accent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(id: &str, parents: &[&str]) -> Commit {
        Commit {
            id: id.into(),
            parents: parents.iter().map(|parent| (*parent).into()).collect(),
            author: String::new(),
            timestamp: 0,
            subject: String::new(),
        }
    }

    #[test]
    fn merge_lanes_follow_git_parents_through_interleaved_commits() {
        let layout = Layout::new(&[
            commit("merge", &["main", "topic"]),
            commit("topic", &["base"]),
            commit("main", &["base"]),
            commit("base", &["outside_visible_history"]),
        ]);
        let [merge, topic, main, base] = &layout.nodes[..] else {
            panic!("one node per commit");
        };
        assert_eq!(merge.lane, 0);
        assert!(merge.outgoing[0] && merge.outgoing[1]);
        assert_eq!(topic.lane, 1);
        assert!(topic.incoming && topic.through[0] && topic.outgoing[1]);
        assert_eq!(main.lane, 0);
        assert!(main.incoming && main.through[1] && main.outgoing[1]);
        assert!(!main.outgoing[0]);
        assert_eq!(base.lane, 1);
        assert!(base.incoming);
        assert_eq!(base.outgoing, [false; MAX_LANES]);
        assert_eq!(layout.indent(), 25.0 + LANE_SPACING);
    }
}
