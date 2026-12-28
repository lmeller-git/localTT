//! The builder of this page, on the storage of the browser.

use std::{cell::RefCell, sync::Arc};

use js_sys::Date;
use localtt_adapter::reference::IndexedSources;
use localtt_core::types::UnixTime;
use web_sys::{Storage, window};

use super::{Builder, MemoryShelf, NoRoom, Shelf};

const PROBE: &str = "localtt.builder.probe";

/// The local storage of the browser. It belongs to the address of the page.
#[derive(Clone, Copy, Debug)]
struct BrowserShelf;

impl BrowserShelf {
    fn storage(self) -> Option<Storage> {
        window()?.local_storage().ok().flatten()
    }

    /// Whether the browser lets this page keep anything.
    fn works(mut self) -> bool {
        let works = self.write(PROBE, "1").is_ok() && self.read(PROBE).is_some();
        self.remove(PROBE);
        works
    }
}

impl Shelf for BrowserShelf {
    fn read(&self, key: &str) -> Option<String> {
        self.storage()?.get_item(key).ok().flatten()
    }

    fn write(&mut self, key: &str, text: &str) -> Result<(), NoRoom> {
        self.storage()
            .and_then(|storage| storage.set_item(key, text).ok())
            .ok_or(NoRoom)
    }

    fn remove(&mut self, key: &str) {
        if let Some(storage) = self.storage() {
            let _ = storage.remove_item(key);
        }
    }

    fn keys(&self) -> Vec<String> {
        let Some(storage) = self.storage() else {
            return Vec::new();
        };
        let count = storage.length().unwrap_or_default();
        (0..count)
            .filter_map(|index| storage.key(index).ok().flatten())
            .collect()
    }
}

fn now() -> UnixTime {
    UnixTime::from_seconds((Date::now() / 1000.0) as i64)
}

/// The builder with the rules it reads. The rules stay when it is opened again.
struct Page {
    rules: Arc<IndexedSources>,
    builder: Builder,
    keeps: bool,
}

impl Page {
    fn open(rules: Arc<IndexedSources>) -> Self {
        let keeps = BrowserShelf.works();
        let shelf: Box<dyn Shelf> = if keeps {
            Box::new(BrowserShelf)
        } else {
            Box::new(MemoryShelf::default())
        };
        Self {
            builder: Builder::open(shelf, Arc::clone(&rules), now),
            rules,
            keeps,
        }
    }
}

thread_local! {
    static PAGE: RefCell<Option<Page>> = const { RefCell::new(None) };
}

fn with_page<T>(task: impl FnOnce(&mut Page) -> T) -> T {
    PAGE.with_borrow_mut(|page| {
        let page = page.get_or_insert_with(|| {
            let rules = IndexedSources::built_in().expect("the rules in the program are whole");
            Page::open(Arc::new(rules))
        });
        task(page)
    })
}

/// Runs `task` with the builder of this page.
pub(crate) fn with<T>(task: impl FnOnce(&mut Builder) -> T) -> T {
    with_page(|page| task(&mut page.builder))
}

/// Whether the browser keeps the characters when the page is closed.
pub(crate) fn keeps() -> bool {
    with_page(|page| page.keeps)
}

/// Reads the characters again, after another tab changed them.
pub(crate) fn reopen() {
    with_page(|page| {
        if page.keeps {
            *page = Page::open(Arc::clone(&page.rules));
        }
    });
}
