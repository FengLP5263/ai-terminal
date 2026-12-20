use crate::project_files::edit::Snapshot;
use egui::{
    Context, Event, Id, ImeEvent, TextBuffer,
    text::{CCursor, CCursorRange, CharIndex},
    text_edit::TextEditState,
};
use std::{any::TypeId, ops::Range};

/// egui's char_limit silently inserts a prefix. Check complete replacements
/// against the encoding of the file, before they reach layout or undo history.
pub(super) struct DraftInput<'a> {
    draft: &'a mut String,
    source: &'a Snapshot,
    removed: Option<(CCursorRange, String)>,
    pub rejected: Option<CCursorRange>,
}

impl<'a> DraftInput<'a> {
    pub fn new(draft: &'a mut String, source: &'a Snapshot) -> Self {
        Self {
            draft,
            source,
            removed: None,
            rejected: None,
        }
    }
}

impl TextBuffer for DraftInput<'_> {
    fn is_mutable(&self) -> bool {
        true
    }

    fn as_str(&self) -> &str {
        self.draft
    }

    fn type_id(&self) -> TypeId {
        TypeId::of::<DraftInput<'static>>()
    }

    fn delete_char_range(&mut self, range: Range<CharIndex>) {
        self.removed = None;
        self.draft.delete_char_range(range);
    }

    fn delete_selected(&mut self, selection: &CCursorRange) -> CCursor {
        // TextEdit deletes the selection immediately before inserting a paste.
        let [start, end] = selection.sorted_cursors();
        self.removed = (!selection.is_empty()).then(|| {
            (
                *selection,
                self.draft.char_range(start.index..end.index).to_owned(),
            )
        });
        self.draft.delete_selected(selection)
    }

    fn insert_text(&mut self, text: &str, at: CharIndex) -> usize {
        let removed = self.removed.take();
        if self.source.fits_edit(self.draft, text) {
            return self.draft.insert_text(text, at);
        }
        if let Some((selection, old)) = removed {
            self.draft.insert_text(&old, at);
            self.rejected = Some(selection);
        } else {
            self.rejected = Some(CCursorRange::one(CCursor::new(at.0)));
        }
        0
    }

    fn replace_with(&mut self, text: &str) {
        // Undo/redo snapshots are complete drafts already accepted by this editor.
        self.removed = None;
        self.draft.replace_with(text);
    }
}

/// Keep the system IME's uncommitted text out of the file and its undo history.
/// On Windows an empty preedit can precede a commit, including in the same frame.
#[derive(Default)]
pub(super) struct Composition {
    active: Option<(String, TextEditState)>,
    deferred: Option<ImeEvent>,
}

impl Composition {
    pub fn draft<'a>(&'a mut self, ctx: &Context, id: Id, draft: &'a mut String) -> &'a mut String {
        let focused = ctx.memory(|m| m.has_focus(id) && m.owns_ime_events(id));
        let composing = focused && ctx.input_mut(|input| self.preedit(&mut input.events));
        if self.deferred.is_some() {
            if focused {
                ctx.request_repaint();
            } else {
                self.deferred = None;
            }
        }
        if !composing {
            if let Some((_, original)) = self.active.take() {
                original.store(ctx, id);
            }
            return draft;
        }
        &mut self
            .active
            .get_or_insert_with(|| {
                let original = TextEditState::load(ctx, id).unwrap_or_default();
                let mut transient = TextEditState::default();
                transient.cursor = original.cursor;
                transient.store(ctx, id);
                (draft.clone(), original)
            })
            .0
    }

    // egui edits a single buffer for the whole frame. Apply real edits first
    // when rapid input delivers e.g. Backspace and the next preedit together.
    fn preedit(&mut self, events: &mut Vec<Event>) -> bool {
        let mut pending = self.deferred.take();
        let mut edit = false;
        let mut composing = self.active.is_some();
        events.retain(|event| {
            match event {
                Event::Ime(ime @ ImeEvent::Preedit { text, .. }) => {
                    pending = (!text.is_empty()).then(|| ime.clone());
                    composing = pending.is_some();
                    return false;
                }
                Event::Ime(ImeEvent::Commit(_))
                | Event::Paste(_)
                | Event::Text(_)
                | Event::Cut
                | Event::Key { pressed: true, .. }
                | Event::PointerButton { pressed: true, .. } => {
                    edit = true;
                    pending = None;
                    composing = false;
                }
                _ => {}
            }
            true
        });
        if edit {
            self.deferred = pending;
            return false;
        }
        if let Some(ime) = pending {
            events.push(Event::Ime(ime));
            return true;
        }
        composing
    }
}

// An isolated rejected replacement must not even move the cursor inside
// TextEdit: its undoer treats a collapsed selection as a new change and clears redo.
// Mixed input (e.g. select-all then paste) is checked against the live DraftInput.
pub(super) fn reject_replacement(ctx: &Context, id: Id, source: &Snapshot, draft: &str) -> bool {
    if ctx.input(|i| i.events.is_empty()) || !ctx.memory(|m| m.has_focus(id)) {
        return false;
    }
    let Some(range) = TextEditState::load(ctx, id)
        .and_then(|s| s.cursor.char_range())
        .filter(|r| !r.is_empty())
    else {
        return false;
    };
    ctx.input_mut(|input| {
        for (i, event) in input.events.iter().enumerate() {
            match event {
                Event::Paste(text) | Event::Text(text) | Event::Ime(ImeEvent::Commit(text)) => {
                    if source.fits_edit(draft, text) {
                        return false;
                    }
                    let mut remaining = draft.to_owned();
                    remaining.delete_selected(&range);
                    if source.fits_edit(&remaining, text) {
                        return false;
                    }
                    input.events.remove(i);
                    return true;
                }
                Event::Key { pressed: true, .. }
                | Event::PointerButton { pressed: true, .. }
                | Event::Cut => return false,
                _ => {}
            }
        }
        false
    })
}
