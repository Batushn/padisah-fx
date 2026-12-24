//! The receiving side of XDND, the X11 drag and drop protocol, for files.
//!
//! https://www.freedesktop.org/wiki/Specifications/XDND/
//!
//! Added for Padisah FX, this is not part of the original baseview.

use std::error::Error;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use keyboard_types::Modifiers;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConnectionExt as _, EventMask, MapState,
    SelectionNotifyEvent, Timestamp, Window as XWindow,
};
use x11rb::{CURRENT_TIME, NONE};

use super::XcbConnection;
use crate::{DropData, DropEffect, EventStatus, MouseEvent, PhyPoint, Point, WindowInfo};

/// The version of the protocol spoken here.
pub(super) const VERSION: u32 = 5;

/// The most a list of files may take, in 32 bit units: 4 MB.
const LONGEST: u32 = 1 << 20;

/// What is held over the window.
struct Session {
    source: XWindow,
    /// The window the source believes it is talking to. Not ours when a parent passed the
    /// messages on, and the source wants to read its own idea back in the answers.
    target: XWindow,
    /// Whether there are files in it at all.
    files: bool,
    at: Point,
    asked: bool,
    data: Option<DropData>,
    /// Whether the handler has been told about it.
    entered: bool,
    /// Let go before the data came.
    dropped: bool,
    accepted: Option<DropEffect>,
}

/// What came out of a message: something for the handler, and whether to answer it.
pub(super) enum Step {
    Nothing,
    Tell(MouseEvent),
}

#[derive(Default)]
pub(super) struct DragNDrop {
    session: Option<Session>,
}

impl DragNDrop {
    /// Whether this message belongs to the protocol.
    pub fn is_for(x: &XcbConnection, event: &ClientMessageEvent) -> bool {
        let a = &x.atoms;
        event.format == 32
            && [a.XdndEnter, a.XdndPosition, a.XdndLeave, a.XdndDrop].contains(&event.type_)
    }

    pub fn message(
        &mut self, x: &XcbConnection, window: XWindow, info: &WindowInfo,
        event: &ClientMessageEvent,
    ) -> Result<Step, Box<dyn Error>> {
        let data = event.data.as_data32();
        let a = &x.atoms;

        // A plugin's window sits in its host's window, and sources only talk to the outermost
        // one they can find. Hand the message on to the window inside that wants it.
        if let Some(child) = child_that_listens(x, window)? {
            x.conn.send_event(false, child, EventMask::NO_EVENT, *event)?;
            x.conn.flush()?;
            return Ok(Step::Nothing);
        }

        if event.type_ == a.XdndEnter {
            let left = self.leave();
            self.session = Some(Session {
                source: data[0],
                target: event.window,
                files: offers_files(x, data)?,
                at: Point::new(0.0, 0.0),
                asked: false,
                data: None,
                entered: false,
                dropped: false,
                accepted: None,
            });
            return Ok(left);
        }

        let Some(session) = self.session.as_mut().filter(|s| s.source == data[0]) else {
            // Someone who never entered still waits for an answer.
            if event.type_ == a.XdndPosition {
                status(x, data[0], event.window, None)?;
            } else if event.type_ == a.XdndDrop {
                finished(x, data[0], event.window, None)?;
            }
            return Ok(Step::Nothing);
        };

        if event.type_ == a.XdndPosition {
            let (root_x, root_y) = ((data[2] >> 16) as i16, (data[2] & 0xffff) as i16);
            let at = x
                .conn
                .translate_coordinates(x.screen().root, window, root_x, root_y)?
                .reply()?;
            session.at =
                PhyPoint::new(i32::from(at.dst_x), i32::from(at.dst_y)).to_logical(info);
            if !session.files {
                status(x, session.source, session.target, None)?;
                return Ok(Step::Nothing);
            }
            if session.data.is_some() {
                return Ok(self.moved());
            }
            // The answer follows once the data is here.
            session.ask(x, window, data[3])?;
            Ok(Step::Nothing)
        } else if event.type_ == a.XdndLeave {
            Ok(self.leave())
        } else {
            if !session.files {
                finished(x, session.source, session.target, None)?;
                self.session = None;
                return Ok(Step::Nothing);
            }
            session.dropped = true;
            if session.data.is_some() {
                return Ok(self.let_go());
            }
            session.ask(x, window, data[2])?;
            Ok(Step::Nothing)
        }
    }

    /// The source handed over its data, or said that it can't.
    pub fn selection(
        &mut self, x: &XcbConnection, window: XWindow, event: &SelectionNotifyEvent,
    ) -> Result<Step, Box<dyn Error>> {
        let Some(session) = self.session.as_mut() else {
            return Ok(Step::Nothing);
        };
        if event.selection != x.atoms.XdndSelection || !session.asked || session.data.is_some() {
            return Ok(Step::Nothing);
        }
        let mut files = Vec::new();
        if event.property != NONE {
            let reply = x
                .conn
                .get_property(true, window, event.property, AtomEnum::ANY, 0, LONGEST)?
                .reply()?;
            if reply.format == 8 {
                files = paths(&reply.value);
            }
        }
        if files.is_empty() {
            session.files = false;
            if session.dropped {
                finished(x, session.source, session.target, None)?;
                self.session = None;
            } else {
                status(x, session.source, session.target, None)?;
            }
            return Ok(Step::Nothing);
        }
        session.data = Some(DropData::Files(files));
        Ok(self.moved())
    }

    /// The handler's word on what it was told, passed on to the source. A second step may follow.
    pub fn answer(
        &mut self, x: &XcbConnection, said: EventStatus,
    ) -> Result<Step, Box<dyn Error>> {
        let Some(session) = self.session.as_mut() else {
            return Ok(Step::Nothing);
        };
        let effect = match said {
            EventStatus::AcceptDrop(effect) => Some(effect),
            _ => None,
        };
        if session.data.is_none() {
            // The drop itself was told, see `let_go`.
            let (source, target) = (session.source, session.target);
            self.session = None;
            finished(x, source, target, effect)?;
            return Ok(Step::Nothing);
        }
        session.accepted = effect;
        if session.dropped {
            return Ok(self.let_go());
        }
        status(x, session.source, session.target, effect)?;
        Ok(Step::Nothing)
    }

    fn moved(&mut self) -> Step {
        let Some(session) = self.session.as_mut() else { return Step::Nothing };
        let Some(data) = session.data.clone() else { return Step::Nothing };
        let (position, modifiers) = (session.at, Modifiers::empty());
        if session.entered {
            Step::Tell(MouseEvent::DragMoved { position, modifiers, data })
        } else {
            session.entered = true;
            Step::Tell(MouseEvent::DragEntered { position, modifiers, data })
        }
    }

    fn let_go(&mut self) -> Step {
        let Some(session) = self.session.as_mut() else { return Step::Nothing };
        let Some(data) = session.data.take() else { return Step::Nothing };
        Step::Tell(MouseEvent::DragDropped {
            position: session.at,
            modifiers: Modifiers::empty(),
            data,
        })
    }

    fn leave(&mut self) -> Step {
        match self.session.take() {
            Some(session) if session.entered => Step::Tell(MouseEvent::DragLeft),
            _ => Step::Nothing,
        }
    }
}

impl Session {
    fn ask(
        &mut self, x: &XcbConnection, window: XWindow, time: Timestamp,
    ) -> Result<(), Box<dyn Error>> {
        if !self.asked {
            self.asked = true;
            let a = &x.atoms;
            let time = if time == 0 { CURRENT_TIME } else { time };
            x.conn.convert_selection(
                window,
                a.XdndSelection,
                a.TextUriList,
                a.XdndSelection,
                time,
            )?;
            x.conn.flush()?;
        }
        Ok(())
    }
}

/// The topmost visible child window that takes drops.
fn child_that_listens(
    x: &XcbConnection, window: XWindow,
) -> Result<Option<XWindow>, Box<dyn Error>> {
    for child in x.conn.query_tree(window)?.reply()?.children.into_iter().rev() {
        // Windows may go away at any time, one that just did is no error.
        let aware = x
            .conn
            .get_property(false, child, x.atoms.XdndAware, AtomEnum::ANY, 0, 1)?
            .reply()
            .map_or(false, |p| p.type_ != NONE);
        let seen = x
            .conn
            .get_window_attributes(child)?
            .reply()
            .map_or(false, |a| a.map_state == MapState::VIEWABLE);
        if aware && seen {
            return Ok(Some(child));
        }
    }
    Ok(None)
}

fn offers_files(x: &XcbConnection, enter: [u32; 5]) -> Result<bool, Box<dyn Error>> {
    let wanted = x.atoms.TextUriList;
    if enter[1] & 1 == 0 {
        return Ok(enter[2..].contains(&wanted));
    }
    let list = x
        .conn
        .get_property(false, enter[0], x.atoms.XdndTypeList, AtomEnum::ATOM, 0, 1024)?
        .reply()?;
    let found = list.value32().map_or(false, |mut types| types.any(|t| t == wanted));
    Ok(found)
}

fn action(x: &XcbConnection, effect: Option<DropEffect>) -> Atom {
    match effect {
        Some(DropEffect::Move) => x.atoms.XdndActionMove,
        Some(DropEffect::Link) => x.atoms.XdndActionLink,
        Some(_) => x.atoms.XdndActionCopy,
        None => NONE,
    }
}

fn status(
    x: &XcbConnection, source: XWindow, target: XWindow, effect: Option<DropEffect>,
) -> Result<(), Box<dyn Error>> {
    // The second bit asks for a message at every move, there is no rectangle to rest in.
    let flags = 2 | u32::from(effect.is_some());
    let event = ClientMessageEvent::new(
        32,
        source,
        x.atoms.XdndStatus,
        [target, flags, 0, 0, action(x, effect)],
    );
    x.conn.send_event(false, source, EventMask::NO_EVENT, event)?;
    x.conn.flush()?;
    Ok(())
}

fn finished(
    x: &XcbConnection, source: XWindow, target: XWindow, effect: Option<DropEffect>,
) -> Result<(), Box<dyn Error>> {
    let event = ClientMessageEvent::new(
        32,
        source,
        x.atoms.XdndFinished,
        [target, u32::from(effect.is_some()), action(x, effect), 0, 0],
    );
    x.conn.send_event(false, source, EventMask::NO_EVENT, event)?;
    x.conn.flush()?;
    Ok(())
}

/// The local files of a `text/uri-list`.
fn paths(list: &[u8]) -> Vec<PathBuf> {
    list.split(|b| matches!(b, b'\r' | b'\n' | 0))
        .filter_map(|line| {
            let rest = line.strip_prefix(b"file:")?;
            // file:///path, file://host/path and the short file:/path
            let path = match rest.strip_prefix(b"//") {
                Some(rest) => &rest[rest.iter().position(|b| *b == b'/')?..],
                None => rest,
            };
            path.starts_with(b"/").then(|| PathBuf::from(OsString::from_vec(unescape(path))))
        })
        .collect()
}

fn unescape(text: &[u8]) -> Vec<u8> {
    let digit = |i: usize| text.get(i).and_then(|b| (*b as char).to_digit(16));
    let mut out = Vec::with_capacity(text.len());
    let mut i = 0;
    while i < text.len() {
        match (text[i], digit(i + 1), digit(i + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push((high * 16 + low) as u8);
                i += 3;
            }
            (b, ..) => {
                out.push(b);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::paths;
    use std::path::PathBuf;

    #[test]
    fn reads_lists_of_files() {
        let list = b"# a comment\r\nfile:///home/me/My%20Pad%20%C3%BC.SerumPreset\r\n\
            file://host/tmp/100%.wav\r\nhttps://example.com/a.wav\r\nfile:/short\r\n";
        let expected: Vec<PathBuf> =
            ["/home/me/My Pad ü.SerumPreset", "/tmp/100%.wav", "/short"].map(Into::into).into();
        assert_eq!(paths(list), expected);
        assert!(paths(b"").is_empty());
        assert!(paths(b"file://nowhere").is_empty());
    }
}
