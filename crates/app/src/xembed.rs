// SPDX-License-Identifier: LGPL-3.0-or-later
//! XEmbed system tray icon (freedesktop "System Tray Protocol"), for X11 trays that do not
//! speak StatusNotifierItem: wmsystemtray in Window Maker, stalonetray, trayer, fbpanel.
//!
//! The icon is a small X window docked into the tray with `SYSTEM_TRAY_REQUEST_DOCK`; the tray
//! reparents it. Left click opens Rustcord; right click opens a small menu drawn with core X
//! fonts. If the tray exits, the main window is shown (so it never stays hidden with no way
//! back) and the icon docks again when a tray reappears.

use std::sync::atomic::Ordering;

use x11rb::connection::Connection;
use x11rb::errors::ReplyOrIdError;
use x11rb::protocol::xproto::*;
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

use rustcord_core::icon;

use crate::tray::{self, ACCENT, ACTIVE, MENU};
use crate::handler;

const SYSTEM_TRAY_REQUEST_DOCK: u32 = 0;
const XEMBED_MAPPED: u32 = 1;
const MENU_BG: u32 = 0x2b2d31;
const MENU_FG: u32 = 0xdbdee1;
const MENU_HI: u32 = 0x5865f2;

type Res<T> = Result<T, ReplyOrIdError>;

struct Atoms {
    tray: Atom,
    opcode: Atom,
    xembed_info: Atom,
    manager: Atom,
    net_wm_name: Atom,
    utf8: Atom,
}

fn atom(conn: &RustConnection, name: &str) -> Res<Atom> {
    Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

impl Atoms {
    fn new(conn: &RustConnection, screen: usize) -> Res<Atoms> {
        Ok(Atoms {
            tray: atom(conn, &format!("_NET_SYSTEM_TRAY_S{screen}"))?,
            opcode: atom(conn, "_NET_SYSTEM_TRAY_OPCODE")?,
            xembed_info: atom(conn, "_XEMBED_INFO")?,
            manager: atom(conn, "MANAGER")?,
            net_wm_name: atom(conn, "_NET_WM_NAME")?,
            utf8: atom(conn, "UTF8_STRING")?,
        })
    }
}

/// True if an XEmbed system tray owns the tray selection on the default screen.
pub fn manager_present() -> bool {
    let Ok((conn, screen)) = x11rb::connect(None) else {
        return false;
    };
    Atoms::new(&conn, screen)
        .ok()
        .and_then(|a| conn.get_selection_owner(a.tray).ok()?.reply().ok())
        .is_some_and(|r| r.owner != x11rb::NONE)
}

struct Menu {
    win: Window,
    hovered: Option<usize>,
    item_h: i16,
    width: u16,
}

struct TrayIcon {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    icon: Window,
    gc: Gcontext,
    text_gc: Gcontext,
    ascent: i16,
    char_w: i16,
    size: (u16, u16),
    manager: Option<Window>,
    menu: Option<Menu>,
    screen_size: (u16, u16),
}

/// Dock the icon and serve it. Blocks for the life of the process; returns `Err` only if the
/// X connection fails.
pub fn run() -> Result<(), String> {
    let mut t = TrayIcon::new().map_err(|e| e.to_string())?;
    t.dock().map_err(|e| e.to_string())?;
    t.event_loop().map_err(|e| e.to_string())
}

impl TrayIcon {
    fn new() -> Res<TrayIcon> {
        let (conn, screen_num) = x11rb::connect(None).map_err(|e| {
            ReplyOrIdError::ConnectionError(x11rb::errors::ConnectionError::IoError(
                std::io::Error::other(e.to_string()),
            ))
        })?;
        let screen = conn.setup().roots[screen_num].clone();
        let atoms = Atoms::new(&conn, screen_num)?;
        let root = screen.root;

        let icon = conn.generate_id()?;
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            icon,
            root,
            0,
            0,
            24,
            24,
            0,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .background_pixmap(u32::from(BackPixmap::PARENT_RELATIVE))
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::BUTTON_PRESS
                        | EventMask::BUTTON_RELEASE
                        | EventMask::STRUCTURE_NOTIFY,
                ),
        )?;
        conn.change_property32(
            PropMode::REPLACE,
            icon,
            atoms.xembed_info,
            atoms.xembed_info,
            &[0, XEMBED_MAPPED],
        )?;
        conn.change_property8(
            PropMode::REPLACE,
            icon,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"rustcord\0Rustcord\0",
        )?;
        conn.change_property8(
            PropMode::REPLACE,
            icon,
            atoms.net_wm_name,
            atoms.utf8,
            b"Rustcord",
        )?;
        // MANAGER announcements (a tray starting) arrive on the root window.
        conn.change_window_attributes(
            root,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?;

        let accent = (ACCENT[0] as u32) << 16 | (ACCENT[1] as u32) << 8 | ACCENT[2] as u32;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, icon, &CreateGCAux::new().foreground(accent))?;

        let font = conn.generate_id()?;
        conn.open_font(font, b"fixed")?;
        let info = conn.query_font(font)?.reply()?;
        let text_gc = conn.generate_id()?;
        conn.create_gc(
            text_gc,
            root,
            &CreateGCAux::new()
                .foreground(MENU_FG)
                .background(MENU_BG)
                .font(font),
        )?;
        conn.flush()?;

        Ok(TrayIcon {
            screen_size: (screen.width_in_pixels, screen.height_in_pixels),
            conn,
            root,
            atoms,
            icon,
            gc,
            text_gc,
            ascent: info.font_ascent,
            char_w: info.max_bounds.character_width.max(6),
            size: (24, 24),
            manager: None,
            menu: None,
        })
    }

    /// Ask the current tray to embed the icon. No tray: wait for a MANAGER announcement.
    fn dock(&mut self) -> Res<()> {
        let owner = self.conn.get_selection_owner(self.atoms.tray)?.reply()?.owner;
        if owner == x11rb::NONE {
            self.manager = None;
            return Ok(());
        }
        // Notice when this tray goes away.
        self.conn.change_window_attributes(
            owner,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?;
        let msg = ClientMessageEvent::new(
            32,
            owner,
            self.atoms.opcode,
            [CURRENT_TIME, SYSTEM_TRAY_REQUEST_DOCK, self.icon, 0, 0],
        );
        self.conn.send_event(false, owner, EventMask::NO_EVENT, msg)?;
        self.conn.flush()?;
        self.manager = Some(owner);
        Ok(())
    }

    fn event_loop(&mut self) -> Res<()> {
        loop {
            let event = self.conn.wait_for_event()?;
            match event {
                Event::Expose(e) if e.window == self.icon && e.count == 0 => self.draw_icon()?,
                Event::Expose(e) if self.menu.as_ref().is_some_and(|m| m.win == e.window) => {
                    self.draw_menu()?
                }
                Event::ConfigureNotify(e) if e.window == self.icon => {
                    self.size = (e.width, e.height);
                    self.draw_icon()?;
                }
                Event::ReparentNotify(e) if e.window == self.icon => {
                    let docked = e.parent != self.root;
                    ACTIVE.store(docked, Ordering::SeqCst);
                    if docked {
                        tray::set_status("active (XEmbed system tray)");
                    } else {
                        // The tray exited and X put the icon back on the root window
                        // (save-set); keep it from showing up as a stray window.
                        self.conn.unmap_window(self.icon)?;
                        self.conn.flush()?;
                    }
                }
                Event::DestroyNotify(e) if Some(e.window) == self.manager => self.tray_lost()?,
                Event::ClientMessage(e)
                    if e.window == self.root
                        && e.type_ == self.atoms.manager
                        && e.data.as_data32()[1] == self.atoms.tray =>
                {
                    // A (new) tray started.
                    if self.manager.is_none() {
                        self.dock()?;
                    }
                }
                Event::ButtonPress(e) => self.on_press(e)?,
                Event::ButtonRelease(e) => self.on_release(e)?,
                Event::MotionNotify(e) => self.on_motion(e)?,
                _ => {}
            }
        }
    }

    fn tray_lost(&mut self) -> Res<()> {
        self.manager = None;
        self.close_menu()?;
        ACTIVE.store(false, Ordering::SeqCst);
        tray::set_status("waiting: the XEmbed tray exited");
        // A window hidden to the tray must not become unreachable.
        handler::request_show_if_hidden();
        // The tray may already be back.
        self.dock()
    }

    /// Draw the application icon (the largest rendering that fits, centred) over the tray's
    /// background. Pixels are drawn as points grouped by colour; mostly transparent pixels are
    /// skipped, so the tray background shows through the rounded corners. Assumes a 24-bit
    /// TrueColor visual, like the menu colours.
    fn draw_icon(&self) -> Res<()> {
        let (w, h) = self.size;
        let (s, px) = icon::rgba_fitting(u32::from(w.min(h)));
        let ox = (i32::from(w) - s as i32) / 2;
        let oy = (i32::from(h) - s as i32) / 2;
        let mut by_colour: std::collections::BTreeMap<u32, Vec<Point>> = Default::default();
        for (i, p) in px.chunks_exact(4).enumerate() {
            if p[3] < 128 {
                continue;
            }
            let (x, y) = ((i as u32 % s) as i32 + ox, (i as u32 / s) as i32 + oy);
            let c = u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]);
            by_colour.entry(c).or_default().push(Point { x: x as i16, y: y as i16 });
        }
        self.conn.clear_area(false, self.icon, 0, 0, 0, 0)?;
        for (c, points) in by_colour {
            self.conn.change_gc(self.gc, &ChangeGCAux::new().foreground(c))?;
            self.conn.poly_point(CoordMode::ORIGIN, self.icon, self.gc, &points)?;
        }
        self.conn.flush()?;
        Ok(())
    }

    fn on_press(&mut self, e: ButtonPressEvent) -> Res<()> {
        if let Some(menu) = &self.menu {
            // A press outside the menu closes it.
            if e.event != menu.win || self.item_at(e.event_x, e.event_y).is_none() {
                self.close_menu()?;
            }
            return Ok(());
        }
        if e.event == self.icon && e.detail == 3 {
            self.open_menu(e.root_x, e.root_y)?;
        }
        Ok(())
    }

    fn on_release(&mut self, e: ButtonReleaseEvent) -> Res<()> {
        if self.menu.as_ref().is_some_and(|m| m.win == e.event) {
            if let Some(i) = self.item_at(e.event_x, e.event_y) {
                self.close_menu()?;
                tray::activate_menu(i);
            }
            return Ok(());
        }
        if self.menu.is_none() && e.event == self.icon && e.detail == 1 {
            handler::request_show();
        }
        Ok(())
    }

    fn on_motion(&mut self, e: MotionNotifyEvent) -> Res<()> {
        let hovered = if self.menu.as_ref().is_some_and(|m| m.win == e.event) {
            self.item_at(e.event_x, e.event_y)
        } else {
            None
        };
        if let Some(menu) = &mut self.menu {
            if menu.hovered != hovered {
                menu.hovered = hovered;
                self.draw_menu()?;
            }
        }
        Ok(())
    }

    fn item_at(&self, x: i16, y: i16) -> Option<usize> {
        let m = self.menu.as_ref()?;
        if x < 0 || y < 0 || x >= m.width as i16 {
            return None;
        }
        let i = (y / m.item_h) as usize;
        (i < MENU.len()).then_some(i)
    }

    fn open_menu(&mut self, rx: i16, ry: i16) -> Res<()> {
        let longest = MENU.iter().map(|s| s.len()).max().unwrap_or(10) as i16;
        let width = (longest * self.char_w + 24) as u16;
        let item_h = self.ascent + 12;
        let height = (item_h * MENU.len() as i16) as u16;
        // Keep the menu on screen: open up/left of the pointer near the bottom/right edge.
        let (sw, sh) = (self.screen_size.0 as i16, self.screen_size.1 as i16);
        let x = if rx + width as i16 > sw { rx - width as i16 } else { rx }.max(0);
        let y = if ry + height as i16 > sh { ry - height as i16 } else { ry }.max(0);

        let win = self.conn.generate_id()?;
        self.conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            win,
            self.root,
            x,
            y,
            width,
            height,
            1,
            WindowClass::INPUT_OUTPUT,
            x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .override_redirect(1)
                .background_pixel(MENU_BG)
                .border_pixel(MENU_HI)
                .event_mask(
                    EventMask::EXPOSURE
                        | EventMask::BUTTON_PRESS
                        | EventMask::BUTTON_RELEASE
                        | EventMask::POINTER_MOTION,
                ),
        )?;
        self.conn.map_window(win)?;
        // Grab so a click anywhere else closes the menu.
        self.conn.grab_pointer(
            true,
            win,
            EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            x11rb::NONE,
            CURRENT_TIME,
        )?;
        self.menu = Some(Menu { win, hovered: None, item_h, width });
        self.conn.flush()?;
        Ok(())
    }

    fn close_menu(&mut self) -> Res<()> {
        if let Some(m) = self.menu.take() {
            self.conn.ungrab_pointer(CURRENT_TIME)?;
            self.conn.destroy_window(m.win)?;
            self.conn.flush()?;
        }
        Ok(())
    }

    fn draw_menu(&self) -> Res<()> {
        let Some(m) = &self.menu else { return Ok(()) };
        for (i, label) in MENU.iter().enumerate() {
            let bg = if m.hovered == Some(i) { MENU_HI } else { MENU_BG };
            let fg = if m.hovered == Some(i) { 0xffffff } else { MENU_FG };
            let top = i as i16 * m.item_h;
            self.conn
                .change_gc(self.text_gc, &ChangeGCAux::new().foreground(bg))?;
            self.conn.poly_fill_rectangle(
                m.win,
                self.text_gc,
                &[Rectangle { x: 0, y: top, width: m.width, height: m.item_h as u16 }],
            )?;
            self.conn
                .change_gc(self.text_gc, &ChangeGCAux::new().foreground(fg).background(bg))?;
            self.conn.image_text8(
                m.win,
                self.text_gc,
                12,
                top + 6 + self.ascent,
                label.as_bytes(),
            )?;
        }
        self.conn.flush()?;
        Ok(())
    }
}
