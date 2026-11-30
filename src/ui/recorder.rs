//! Shortcut recorder, like Clipy's: a field showing its shortcuts as pills
//! (⇧⌘B) and a + to add one. Click a pill (or +) and press the keys: the
//! combination is kept. While recording, Esc cancels and ⌫ removes the
//! shortcut, and crabclip's own global shortcuts are paused so pressing one
//! doesn't open its window.

use super::app;
use crate::hotkeys::{self, Recorded};
use crate::settings::Settings;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSBezierPath, NSColor, NSEvent, NSEventModifierFlags, NSFont, NSResponder, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use std::cell::{Cell, RefCell};

/// The shortcuts a recorder edits.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    History,
    Folders,
    Prefs,
    /// The folder at this path (the snippet editor's folder pane).
    Folder(String),
}

impl Target {
    /// Its shortcuts as set.
    fn specs(&self, s: &Settings) -> Vec<String> {
        match self {
            Target::History => hotkeys::split(&s.hotkey),
            Target::Folders => hotkeys::split(&s.folder_hotkey),
            Target::Prefs => hotkeys::split(&s.prefs_hotkey),
            Target::Folder(path) => s
                .folder_shortcuts
                .iter()
                .filter(|f| f.folder.to_lowercase() == path.to_lowercase())
                .flat_map(|f| hotkeys::split(&f.hotkey))
                .collect(),
        }
    }

    /// Settings with `specs` as its shortcuts.
    fn apply(&self, s: &mut Settings, specs: &[String]) {
        let list = hotkeys::join(specs);
        match self {
            Target::History => s.hotkey = list,
            Target::Folders => s.folder_hotkey = list,
            Target::Prefs => s.prefs_hotkey = list,
            Target::Folder(path) => {
                // One entry per folder.
                s.folder_shortcuts.retain(|f| f.folder.to_lowercase() != path.to_lowercase());
                if !list.is_empty() {
                    s.folder_shortcuts.push(crate::settings::FolderShortcut { folder: path.clone(), hotkey: list });
                }
            }
        }
    }
}

const PILL_H: f64 = 22.0;
const GAP: f64 = 6.0;
const ADD_W: f64 = 26.0;

/// What is drawn where.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Shortcut(usize),
    /// The + (or, while recording a new one, its pill).
    Add,
}

pub struct RecorderIvars {
    target: RefCell<Target>,
    specs: RefCell<Vec<String>>,
    /// Which shortcut is being recorded (`specs.len()`: a new one).
    recording: Cell<Option<usize>>,
    /// Modifiers held while recording ("⌃⌥").
    held: RefCell<String>,
    placeholder: String,
}

define_class!(
    #[unsafe(super(NSView, NSResponder))]
    #[thread_kind = MainThreadOnly]
    #[name = "CrabclipShortcutRecorder"]
    #[ivars = RecorderIvars]
    pub struct Recorder;

    impl Recorder {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _ev: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            self.stop();
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, ev: &NSEvent) {
            let p = self.convertPoint_fromView(ev.locationInWindow(), None);
            let hit = self.parts().into_iter().find(|(r, _)| p.x >= r.origin.x && p.x <= r.origin.x + r.size.width).map(|(_, part)| part);
            let n = self.ivars().specs.borrow().len();
            match hit {
                Some(Part::Shortcut(i)) => self.start(i),
                Some(Part::Add) => self.start(n),
                // Empty: the field itself records the first one.
                None if n == 0 => self.start(0),
                None => {}
            }
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, ev: &NSEvent) {
            if self.ivars().recording.get().is_some() {
                self.pressed(ev);
                return;
            }
            // Focused with Tab: Space or ⏎ records a new one.
            if matches!(ev.keyCode(), 49 | 36 | 76) {
                let n = self.ivars().specs.borrow().len();
                self.start(n);
                return;
            }
            unsafe { msg_send![super(self), keyDown: ev] }
        }

        // ⌘ and ⌃ combinations come here before keyDown (and before the menus).
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, ev: &NSEvent) -> bool {
            self.key_equivalent(ev)
        }

        #[unsafe(method(flagsChanged:))]
        fn flags_changed(&self, ev: &NSEvent) {
            if self.ivars().recording.get().is_some() {
                let (ctrl, alt, shift, cmd) = mods(ev);
                let held: String =
                    [(ctrl, '⌃'), (alt, '⌥'), (shift, '⇧'), (cmd, '⌘')].iter().filter(|(on, _)| *on).map(|(_, c)| *c).collect();
                *self.ivars().held.borrow_mut() = held;
                self.setNeedsDisplay(true);
            }
        }
    }
);

fn mods(ev: &NSEvent) -> (bool, bool, bool, bool) {
    let f = ev.modifierFlags();
    (
        f.contains(NSEventModifierFlags::Control),
        f.contains(NSEventModifierFlags::Option),
        f.contains(NSEventModifierFlags::Shift),
        f.contains(NSEventModifierFlags::Command),
    )
}

impl Recorder {
    pub fn new(mtm: MainThreadMarker, frame: NSRect, target: Target, placeholder: &str) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(RecorderIvars {
            target: RefCell::new(target),
            specs: RefCell::new(Vec::new()),
            recording: Cell::new(None),
            held: RefCell::new(String::new()),
            placeholder: placeholder.to_string(),
        });
        let r: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        r.reload();
        r
    }

    /// Point it at other shortcuts (the snippet editor's selected folder).
    pub fn set_target(&self, target: Target) {
        self.cancel();
        *self.ivars().target.borrow_mut() = target;
        self.reload();
    }

    /// Show the shortcuts as set now.
    pub fn reload(&self) {
        let specs = self.ivars().target.borrow().specs(&app().settings.borrow());
        *self.ivars().specs.borrow_mut() = specs;
        self.setNeedsDisplay(true);
    }

    /// Stop recording, nothing changed (settings reloaded under it).
    pub fn cancel(&self) {
        self.stop();
    }

    fn start(&self, i: usize) {
        // Only on screen, where it gets the keys.
        let Some(w) = self.window() else { return };
        w.makeFirstResponder(Some(self));
        if self.ivars().recording.get().is_none() {
            app().suspend_hotkeys();
        }
        self.ivars().recording.set(Some(i));
        self.ivars().held.borrow_mut().clear();
        self.setNeedsDisplay(true);
    }

    fn stop(&self) {
        if self.ivars().recording.take().is_some() {
            self.ivars().held.borrow_mut().clear();
            app().register_hotkeys();
            self.setNeedsDisplay(true);
        }
    }

    fn key_equivalent(&self, ev: &NSEvent) -> bool {
        if self.ivars().recording.get().is_none() {
            return false;
        }
        self.pressed(ev);
        true
    }

    /// A key pressed while recording.
    fn pressed(&self, ev: &NSEvent) {
        let Some(i) = self.ivars().recording.get() else { return };
        let (ctrl, alt, shift, cmd) = mods(ev);
        let mut specs = self.ivars().specs.borrow().clone();
        match hotkeys::record(ev.keyCode(), ctrl, alt, shift, cmd) {
            Recorded::Cancel => self.stop(),
            Recorded::Remove => {
                self.stop();
                if i < specs.len() {
                    specs.remove(i);
                    self.save(specs, "");
                }
            }
            Recorded::Rejected(why) => {
                self.stop();
                app().confirm("Cannot use that shortcut", &why, "OK");
            }
            Recorded::Shortcut(spec) => {
                self.stop();
                if i < specs.len() {
                    specs[i] = spec.clone();
                } else {
                    specs.push(spec.clone());
                }
                self.save(specs, &spec);
            }
        }
    }

    /// Set these as the target's shortcuts (checked, registered, saved; an
    /// alert says why if not) and show what the settings hold then.
    fn save(&self, specs: Vec<String>, typed: &str) {
        let target = self.ivars().target.borrow().clone();
        super::prefs::set_hotkeys(typed, |s| target.apply(s, &specs));
        self.reload();
    }

    /// Where each pill goes, left to right.
    fn parts(&self) -> Vec<(NSRect, Part)> {
        let specs = self.ivars().specs.borrow();
        let rec = self.ivars().recording.get();
        let font = NSFont::systemFontOfSize(12.0);
        let y = ((self.bounds().size.height - PILL_H) / 2.0).floor();
        let mut x = 0.0;
        let mut out = Vec::new();
        for i in 0..specs.len() {
            let w = text_width(&self.label(Some(i)), &font) + 20.0;
            out.push((NSRect::new(NSPoint::new(x, y), NSSize::new(w, PILL_H)), Part::Shortcut(i)));
            x += w + GAP;
        }
        let w = if rec == Some(specs.len()) { text_width(&self.label(None), &font) + 20.0 } else { ADD_W };
        out.push((NSRect::new(NSPoint::new(x, y), NSSize::new(w, PILL_H)), Part::Add));
        out
    }

    /// What pill `i` (None: the new one) reads.
    fn label(&self, i: Option<usize>) -> String {
        let rec = self.ivars().recording.get();
        let specs = self.ivars().specs.borrow();
        let n = specs.len();
        if rec == Some(i.unwrap_or(n)) {
            let held = self.ivars().held.borrow();
            return if held.is_empty() { "Type shortcut…".into() } else { format!("{held}…") };
        }
        i.and_then(|i| specs.get(i)).map(|s| hotkeys::label(s)).unwrap_or_else(|| "+".into())
    }

    fn draw(&self) {
        let font = NSFont::systemFontOfSize(12.0);
        let rec = self.ivars().recording.get();
        let n = self.ivars().specs.borrow().len();
        let parts = self.parts();
        for (r, part) in &parts {
            let recording = match part {
                Part::Shortcut(i) => rec == Some(*i),
                Part::Add => rec == Some(n),
            };
            let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(*r, 6.0, 6.0);
            if recording {
                NSColor::controlAccentColor().colorWithAlphaComponent(0.15).setFill();
                path.fill();
                NSColor::controlAccentColor().setStroke();
                path.setLineWidth(2.0);
            } else {
                NSColor::controlColor().setFill();
                path.fill();
                NSColor::separatorColor().setStroke();
                path.setLineWidth(1.0);
            }
            path.stroke();
            let text = match part {
                Part::Shortcut(i) => self.label(Some(*i)),
                Part::Add => self.label(None),
            };
            let color = if recording { NSColor::controlAccentColor() } else { NSColor::labelColor() };
            let inner = NSRect::new(NSPoint::new(r.origin.x + 10.0, r.origin.y), NSSize::new(r.size.width - 20.0, r.size.height));
            let inner = if matches!(part, Part::Add) && !recording { *r } else { inner };
            super::draw::draw_text_centered(&text, inner, &font, &color);
        }
        // Nothing set and not recording: say what a click does.
        if n == 0 && rec.is_none() {
            let x = parts.last().map(|(r, _)| r.origin.x + r.size.width + 10.0).unwrap_or(0.0);
            let r = NSRect::new(NSPoint::new(x, 0.0), NSSize::new(self.bounds().size.width - x, self.bounds().size.height));
            super::draw::draw_text(&self.ivars().placeholder, r, &font, &NSColor::tertiaryLabelColor(), false);
        }
    }
}

fn text_width(text: &str, font: &NSFont) -> f64 {
    super::draw::text_size(text, font).width.ceil()
}
