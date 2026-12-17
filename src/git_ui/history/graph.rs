use crate::{chrome, git::Commit};
use egui::{Color32, Painter, Rect, Stroke, epaint::CubicBezierShape, pos2};
use std::collections::HashSet;

const MAX_LANES: usize = 4;
const LANE_SPACING: f32 = 12.0;
const CURRENT_BRANCH_GREEN: Color32 = Color32::from_rgb(42, 219, 92);
const TRACK_COLORS: [Color32; MAX_LANES] = [
    CURRENT_BRANCH_GREEN,
    chrome::WORKING,
    chrome::WAITING,
    chrome::FAILED,
];

#[derive(Clone, Copy)]
struct Track<'a> {
    target: &'a str,
    color: usize,
}

fn free_color(active: &[Option<Track<'_>>; MAX_LANES], reserved: Option<usize>) -> usize {
    (1..MAX_LANES)
        .find(|&color| {
            reserved != Some(color) && !active.iter().flatten().any(|track| track.color == color)
        })
        .unwrap_or(MAX_LANES)
}

fn track_color(color: usize) -> Color32 {
    TRACK_COLORS
        .get(color)
        .copied()
        .unwrap_or(chrome::SECONDARY)
}

fn track_stroke(color: usize) -> Stroke {
    Stroke::new(1.25, track_color(color))
}

fn paint_curve(painter: &Painter, from: egui::Pos2, to: egui::Pos2, stroke: Stroke) {
    let turn = from.y + (to.y - from.y) * 0.6;
    painter.add(CubicBezierShape::from_points_stroke(
        [from, pos2(from.x, turn), pos2(to.x, turn), to],
        false,
        Color32::TRANSPARENT,
        stroke,
    ));
}

pub(super) struct Layout {
    pub(super) nodes: Vec<Node>,
    last_lane: usize,
}

pub(super) struct Node {
    lane: usize,
    color: usize,
    incoming: [Option<usize>; MAX_LANES],
    head: bool,
    merge: bool,
    through: [Option<usize>; MAX_LANES],
    outgoing: [Option<usize>; MAX_LANES],
}

impl Layout {
    pub(super) fn new(commits: &[Commit]) -> Self {
        let mut remaining: HashSet<_> = commits.iter().map(|commit| commit.id.as_str()).collect();
        let mut active: [Option<Track<'_>>; MAX_LANES] = [None; MAX_LANES];
        let mut nodes = Vec::with_capacity(commits.len());
        let mut last_lane = 0;

        for commit in commits {
            let current = commit.id.as_str();
            remaining.remove(current);
            let head = nodes.is_empty();
            let incoming = active.each_mut().map(|track| {
                if track.is_some_and(|track| track.target == current) {
                    track.take().map(|track| track.color)
                } else {
                    None
                }
            });
            let lane = if head {
                0
            } else {
                incoming
                    .iter()
                    .position(Option::is_some)
                    .or_else(|| (1..MAX_LANES).find(|&index| active[index].is_none()))
                    // Dense merges keep the subject visible in the narrow workbench.
                    .unwrap_or(MAX_LANES)
            };
            let color = if head {
                0
            } else {
                incoming
                    .get(lane)
                    .copied()
                    .flatten()
                    .unwrap_or_else(|| free_color(&active, None))
            };
            let through = active.map(|track| track.map(|track| track.color));
            let mut outgoing = [None; MAX_LANES];
            for (index, parent) in commit.parents.iter().map(String::as_str).enumerate() {
                if !remaining.contains(parent) {
                    continue;
                }
                let target = if index == 0 && lane == 0 {
                    // Keep the current branch straight even if a side track already leads to
                    // this ancestor. Draw both incoming edges when we reach the ancestor.
                    Some(0)
                } else {
                    active
                        .iter()
                        .position(|track| track.is_some_and(|track| track.target == parent))
                        .or_else(|| {
                            if index == 0 && lane < MAX_LANES {
                                Some(lane)
                            } else {
                                (1..MAX_LANES).find(|&index| active[index].is_none())
                            }
                        })
                };
                if let Some(target) = target {
                    let target_color = match active[target] {
                        // Prefer the higher-priority color on the shared first-parent route.
                        Some(track) if index == 0 => track.color.min(color),
                        Some(track) => track.color,
                        None if index == 0 => color,
                        None => free_color(&active, Some(color)),
                    };
                    active[target] = Some(Track {
                        target: parent,
                        color: target_color,
                    });
                    outgoing[target] = Some(target_color);
                    last_lane = last_lane.max(target);
                }
            }
            last_lane = last_lane.max(lane);
            nodes.push(Node {
                lane,
                color,
                incoming,
                head,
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
    pub(super) fn color(&self) -> Color32 {
        track_color(self.color)
    }

    pub(super) fn paint(
        &self,
        painter: &Painter,
        row: Rect,
        bottom: f32,
        selected: bool,
        hovered: bool,
        background: Color32,
    ) {
        let top = row.top();
        let bend = row.bottom();
        let x = |lane| row.left() + 8.0 + lane as f32 * LANE_SPACING;
        let center = pos2(x(self.lane), row.center().y);
        let line = track_stroke(self.color);
        let accent = line.color;

        for index in 0..MAX_LANES {
            let track = x(index);
            if let Some(color) = self.incoming[index] {
                let from = pos2(track, top);
                let stroke = track_stroke(color);
                if index == self.lane {
                    painter.line_segment([from, center], stroke);
                } else {
                    paint_curve(painter, from, center, stroke);
                }
            }
            let incoming = self.through[index];
            let outgoing = self.outgoing[index];
            if let Some(color) = incoming {
                let end = if outgoing.is_some_and(|next| next != color) {
                    bend
                } else {
                    bottom
                };
                painter.line_segment([pos2(track, top), pos2(track, end)], track_stroke(color));
            }
            if let Some(color) = outgoing {
                let outgoing_stroke = track_stroke(color);
                if index == self.lane {
                    painter.line_segment([center, pos2(track, bottom)], outgoing_stroke);
                } else {
                    // Keep the checked-out branch green only on its vertical track.
                    // A side track joining an existing route carries its color to the join.
                    let curve_stroke = if self.lane != 0 && incoming.is_some() {
                        line
                    } else {
                        outgoing_stroke
                    };
                    paint_curve(painter, center, pos2(track, bend), curve_stroke);
                    if incoming != Some(color) && bottom > bend {
                        painter.line_segment(
                            [pos2(track, bend), pos2(track, bottom)],
                            outgoing_stroke,
                        );
                    }
                }
            }
        }

        // Qoder reveals the outer pixel of the node on row hover. Only grow
        // the outside edge, keeping both the lane and the inner symbol fixed.
        let radius = if self.head {
            6.0
        } else if self.merge || selected {
            5.0
        } else {
            4.0
        };
        painter.circle_filled(center, radius + if hovered { 1.0 } else { 0.0 }, accent);
        if self.head || self.merge || selected {
            painter.circle_filled(center, radius - 1.5, background);
            if self.head {
                painter.circle_filled(center, 2.0, accent);
            } else if self.merge && selected {
                painter.circle_filled(center, 1.55, accent);
            }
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
        assert!(merge.head);
        assert!(!topic.head && !main.head && !base.head);
        assert_eq!(merge.color, 0);
        assert_eq!(merge.outgoing, [Some(0), Some(1), None, None]);
        assert_eq!((topic.lane, topic.color), (1, 1));
        assert_eq!(topic.incoming[1], Some(1));
        assert_eq!(topic.through[0], Some(0));
        assert_eq!(topic.outgoing[1], Some(1));
        assert_eq!((main.lane, main.color), (0, 0));
        assert_eq!(main.incoming[0], Some(0));
        assert_eq!(main.through[1], Some(1));
        assert_eq!(main.outgoing[0], Some(0));
        assert_eq!(main.outgoing[1], None);
        assert_eq!((base.lane, base.color), (0, 0));
        assert_eq!(base.incoming, [Some(0), Some(1), None, None]);
        assert_eq!(base.outgoing, [None; MAX_LANES]);
        assert_eq!(layout.indent(), 25.0 + LANE_SPACING);
    }

    #[test]
    fn only_the_current_branch_can_use_the_left_lane() {
        let layout = Layout::new(&[
            commit("head", &["parent"]),
            commit("parent", &["oldest"]),
            commit("oldest", &[]),
        ]);
        assert!(
            layout
                .nodes
                .iter()
                .all(|node| node.lane == 0 && node.color() == CURRENT_BRANCH_GREEN)
        );

        let partial = Layout::new(&[
            commit("head", &["next_page", "topic"]),
            commit("topic", &["older_topic"]),
            commit("older_topic", &[]),
        ]);
        assert!(
            partial.nodes[1..]
                .iter()
                .all(|node| node.lane == 1 && node.color() == chrome::WORKING)
        );
    }

    #[test]
    fn split_and_join_curves_match_their_branch_nodes() {
        let layout = Layout::new(&[
            commit("merge", &["main", "topic", "other"]),
            commit("main", &["base", "topic"]),
            commit("topic", &["base"]),
            commit("other", &["base"]),
            commit("base", &[]),
        ]);
        let ctx = egui::Context::default();
        let output = ctx.run_ui(Default::default(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for node in &layout.nodes {
                let (row, _) =
                    ui.allocate_exact_size(egui::vec2(160.0, 22.0), egui::Sense::hover());
                node.paint(
                    ui.painter(),
                    row,
                    row.bottom(),
                    false,
                    false,
                    Color32::BLACK,
                );
            }
        });
        let curves: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|entry| {
                if let egui::Shape::CubicBezier(curve) = &entry.shape
                    && let egui::epaint::ColorMode::Solid(color) = curve.stroke.color
                {
                    Some(color)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            curves,
            [
                chrome::WORKING,
                chrome::WAITING,
                chrome::WORKING,
                chrome::WORKING,
                chrome::WAITING,
            ]
        );
        for (index, expected) in [
            (1, CURRENT_BRANCH_GREEN),
            (2, chrome::WORKING),
            (3, chrome::WAITING),
            (4, CURRENT_BRANCH_GREEN),
        ] {
            let node = layout.nodes.get(index).unwrap();
            assert_eq!(track_stroke(node.color).color, expected);
        }
    }
}
