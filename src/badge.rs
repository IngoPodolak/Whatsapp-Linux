//! Number of new messages on the dock icon.
//!
//! Sent as the D-Bus signal com.canonical.Unity.LauncherEntry.Update, which Ubuntu Dock, Dash to Dock,
//! Dash to Panel, KDE and the RAIDPool OS dock understand.

use gio::prelude::*;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

const APP_URI: &str = "application://whatsapp-linux.desktop";
/// A dock that started later or was reloaded gets the number again after this many seconds.
const REPEAT_S: u32 = 30;

pub struct Badge {
    bus: Option<gio::DBusConnection>,
    count: Rc<Cell<u32>>,
}

impl Badge {
    pub fn new() -> Self {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok();
        let count = Rc::new(Cell::new(0));
        if let Some(b) = bus.clone() {
            let c = count.clone();
            glib::timeout_add_seconds_local(REPEAT_S, move || {
                if c.get() > 0 {
                    emit(&b, c.get());
                }
                glib::ControlFlow::Continue
            });
        }
        Badge { bus, count }
    }

    pub fn set(&self, n: u32) {
        self.count.set(n);
        if let Some(b) = &self.bus {
            emit(b, n);
            let _ = b.flush_sync(gio::Cancellable::NONE);
        }
    }
}

fn emit(bus: &gio::DBusConnection, n: u32) {
    let props: HashMap<&str, glib::Variant> =
        HashMap::from([("count", i64::from(n).to_variant()), ("count-visible", (n > 0).to_variant())]);
    let _ = bus.emit_signal(
        None,
        "/com/canonical/unity/launcherentry/whatsapp",
        "com.canonical.Unity.LauncherEntry",
        "Update",
        Some(&(APP_URI, props).to_variant()),
    );
}
