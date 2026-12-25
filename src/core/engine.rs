use super::history::{self, History};
use super::item::{Item, Outcome, Task, rank};
use super::matcher::{Hay, Needle};
use super::provider::{Provider, Query, Scope, Speed};
use crate::platform::layout;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Condvar, Mutex};

const MAX_RESULTS: usize = 60;
const HOME_ITEMS: usize = 8;
/// What was really typed wins over what another keyboard language makes of it.
const OTHER_READING: i32 = 40;

/// Results of a background provider, tagged with the query they answer.
pub struct Batch {
    pub slot: usize,
    pub generation: u64,
    pub items: Vec<Item>,
}

/// Hands finished batches to the UI thread.
pub type Deliver = Arc<dyn Fn(Batch) + Send + Sync>;

/// Holds only the newest request, so a slow provider never works through a backlog.
#[derive(Default)]
struct Mailbox {
    request: Mutex<Option<(u64, Vec<Query>)>>,
    signal: Condvar,
}

struct Slot {
    provider: Arc<dyn Provider>,
    mailbox: Option<Arc<Mailbox>>,
    /// Latest items of a background provider.
    cached: Vec<Item>,
}

struct Entry {
    provider: &'static str,
    scope: Scope,
    title: Hay,
    keywords: Vec<Hay>,
}

pub struct Engine {
    slots: Vec<Slot>,
    scopes: Vec<Entry>,
    pub history: History,
    generation: u64,
}

/// A bug in one provider must not take the palette down.
fn ask(p: &dyn Provider, q: &Query, out: &mut Vec<Item>) {
    let mut items = Vec::new();
    if catch_unwind(AssertUnwindSafe(|| p.query(q, &mut items))).is_ok() {
        out.append(&mut items);
    }
}

/// Answers to every reading of the query.
fn ask_all(p: &dyn Provider, readings: &[Query], out: &mut Vec<Item>) {
    for (n, q) in readings.iter().enumerate() {
        let from = out.len();
        ask(p, q, out);
        for i in out[from..].iter_mut().filter(|i| n > 0 && i.score > rank::LAST_RESORT) {
            i.score = (i.score - OTHER_READING).max(rank::LAST_RESORT + 1);
        }
    }
}

impl Engine {
    pub fn new(providers: Vec<Arc<dyn Provider>>, history: History, deliver: Deliver) -> Self {
        let scopes = providers
            .iter()
            .filter_map(|p| {
                p.scope().map(|scope| Entry {
                    provider: p.id(),
                    title: Hay::new(scope.title),
                    keywords: scope.keywords.split('|').map(Hay::new).collect(),
                    scope,
                })
            })
            .collect();
        let slots = providers
            .into_iter()
            .enumerate()
            .map(|(slot, provider)| {
                let mailbox = (provider.speed() == Speed::Background).then(|| {
                    let mailbox = Arc::new(Mailbox::default());
                    let (p, m, d) = (provider.clone(), mailbox.clone(), deliver.clone());
                    std::thread::Builder::new().name(p.id().into()).spawn(move || serve(slot, p, m, d)).unwrap();
                    mailbox
                });
                Slot { provider, mailbox, cached: Vec::new() }
            })
            .collect();
        Self { slots, scopes, history, generation: 0 }
    }

    pub fn on_summon(&mut self) {
        layout::refresh();
        for s in &mut self.slots {
            s.cached.clear();
            s.provider.on_summon();
        }
    }

    pub fn status(&self) -> Option<String> {
        self.slots.iter().find_map(|s| s.provider.status())
    }

    pub fn scope(&self, id: &str) -> Option<&Scope> {
        self.scopes.iter().find(|e| e.provider == id).map(|e| &e.scope)
    }

    /// Answers from every instant provider now and wakes the background ones.
    pub fn search(&mut self, raw: &str, scope: Option<&str>) -> Vec<Item> {
        self.generation += 1;
        let readings = Query::readings(raw, scope.is_some());
        let empty = readings[0].is_empty();
        let needles: Vec<Needle> = readings.iter().map(|q| Needle::new(&q.text)).collect();
        for s in &mut self.slots {
            let Some(mailbox) = &s.mailbox else { continue };
            let wanted = match scope {
                Some(id) => id == s.provider.id(),
                None => !empty,
            };
            if !wanted {
                s.cached.clear();
                *mailbox.request.lock().unwrap() = None;
                continue;
            }
            // Until fresh results arrive keep the old ones that still fit, so the
            // list does not blink on every keystroke.
            if !empty {
                s.cached.retain(|i| {
                    let title = Hay::new(&i.title);
                    needles.iter().any(|n| n.score(&title).is_some())
                });
            }
            *mailbox.request.lock().unwrap() = Some((self.generation, readings.clone()));
            mailbox.signal.notify_one();
        }
        self.collect(&readings, scope)
    }

    /// Puts the same query to the background providers once more. What they
    /// answered before stays until then.
    pub fn ask_again(&self, raw: &str, scope: Option<&str>) {
        let readings = Query::readings(raw, scope.is_some());
        if scope.is_none() && readings[0].is_empty() {
            return;
        }
        for s in self.slots.iter().filter(|s| scope.is_none_or(|id| id == s.provider.id())) {
            if let Some(mailbox) = &s.mailbox {
                *mailbox.request.lock().unwrap() = Some((self.generation, readings.clone()));
                mailbox.signal.notify_one();
            }
        }
    }

    /// Stores a background batch. False if it answers an outdated query.
    pub fn accept(&mut self, batch: Batch) -> bool {
        if batch.generation != self.generation {
            return false;
        }
        self.slots[batch.slot].cached = batch.items;
        true
    }

    /// Current results, without disturbing the background providers.
    pub fn current(&self, raw: &str, scope: Option<&str>) -> Vec<Item> {
        self.collect(&Query::readings(raw, scope.is_some()), scope)
    }

    fn collect(&self, readings: &[Query], scope: Option<&str>) -> Vec<Item> {
        let mut out = Vec::new();
        let empty = readings[0].is_empty();
        if scope.is_none() && empty {
            return self.home();
        }
        let asked = || self.slots.iter().filter(|s| scope.is_none_or(|id| id == s.provider.id()));
        for s in asked() {
            if s.mailbox.is_some() {
                out.extend(s.cached.iter().cloned());
            } else {
                ask_all(&*s.provider, readings, &mut out);
            }
        }
        if scope.is_none() {
            for (n, q) in readings.iter().enumerate() {
                let needle = Needle::new(&q.text);
                let base = rank::SCOPE - if n > 0 { OTHER_READING } else { 0 };
                for e in &self.scopes {
                    if let Some(s) = needle.score_keyed(&e.title, &e.keywords) {
                        out.push(e.item().score(s + base));
                    }
                }
            }
        }
        if !empty {
            let now = history::now();
            for i in out.iter_mut().filter(|i| i.remember) {
                i.score += readings.iter().map(|q| self.history.boost(&q.lower, &i.id, now)).max().unwrap_or(0);
            }
        }
        out.sort_by(|a, b| b.score.cmp(&a.score));
        let mut seen = std::collections::HashSet::new();
        out.retain(|i| seen.insert(i.id.clone()));
        // Start already lists some of the classic tools; one entry is enough.
        let apps: Vec<String> = out.iter().filter(|i| i.kind == "App").map(|i| i.title.to_lowercase()).collect();
        out.retain(|i| i.kind != "Tool" || !apps.contains(&i.title.to_lowercase()));
        out.truncate(MAX_RESULTS);
        if !empty {
            out.extend(asked().filter_map(|s| s.provider.last_row(readings)));
        }
        out
    }

    fn home(&self) -> Vec<Item> {
        let mut out = Vec::new();
        // Providers may surface live state (running timers) for an empty query.
        let empty = Query::default();
        for s in self.slots.iter().filter(|s| s.mailbox.is_none()) {
            ask(&*s.provider, &empty, &mut out);
        }
        out.truncate(3);
        let starters = crate::providers::STARTERS.iter().map(|s| s.to_string());
        for id in self.history.top(HOME_ITEMS).into_iter().chain(starters) {
            if out.len() >= HOME_ITEMS {
                break;
            }
            if out.iter().all(|i: &Item| i.id != id)
                && let Some(item) = self.resolve(&id)
            {
                out.push(item);
            }
        }
        out
    }

    fn resolve(&self, id: &str) -> Option<Item> {
        if let Some(scope) = id.strip_prefix("scope:") {
            return self.scopes.iter().find(|e| e.provider == scope).map(|e| e.item());
        }
        let owner = id.split(':').next()?;
        self.slots.iter().find(|s| s.provider.id() == owner)?.provider.resolve(id)
    }
}

impl Entry {
    fn item(&self) -> Item {
        let id = self.provider;
        Item::new(format!("scope:{id}"), self.scope.title, "Browse", self.scope.icon.clone())
            .subtitle(self.scope.subtitle)
            .task(Task::inline("Browse", "browse", '\u{e8fd}', move || Outcome::Enter(id)))
    }
}

fn serve(slot: usize, provider: Arc<dyn Provider>, mailbox: Arc<Mailbox>, deliver: Deliver) {
    crate::platform::init_thread();
    loop {
        let (generation, readings) = {
            let mut r = mailbox.request.lock().unwrap();
            loop {
                match r.take() {
                    Some(q) => break q,
                    None => r = mailbox.signal.wait(r).unwrap(),
                }
            }
        };
        let mut items = Vec::new();
        ask_all(&*provider, &readings, &mut items);
        deliver(Batch { slot, generation, items });
    }
}
