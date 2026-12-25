use super::history::{self, History};
use super::item::{Item, Outcome, Task, rank};
use super::map::Seen;
use super::matcher::{Hay, Needle};
use super::provider::{Provider, Query, Scope, Speed};
use crate::platform::{self, layout};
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
    state: Mutex<Pending>,
    signal: Condvar,
}

#[derive(Default)]
struct Pending {
    request: Option<(u64, Vec<Query>)>,
    /// A thread is serving this. It ends when nothing was asked for a while.
    served: bool,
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
    deliver: Deliver,
}

/// Answers to every reading of the query.
fn ask_all(p: &dyn Provider, readings: &[Query], out: &mut Vec<Item>) {
    for (n, q) in readings.iter().enumerate() {
        let from = out.len();
        p.query(q, out);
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
            .map(|provider| {
                let mailbox = (provider.speed() == Speed::Background).then(|| Arc::new(Mailbox::default()));
                Slot { provider, mailbox, cached: Vec::new() }
            })
            .collect();
        Self { slots, scopes, history, generation: 0, deliver }
    }

    /// Puts a query to a background provider.
    fn post(&self, slot: usize, readings: Vec<Query>) {
        let Slot { provider, mailbox: Some(mailbox), .. } = &self.slots[slot] else {
            return;
        };
        let mut pending = mailbox.state.lock().unwrap();
        pending.request = Some((self.generation, readings));
        if pending.served {
            mailbox.signal.notify_one();
        } else {
            pending.served = true;
            let (p, m, d) = (provider.clone(), mailbox.clone(), self.deliver.clone());
            platform::spawn(provider.id(), move || serve(slot, p, m, d));
        }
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
        for slot in 0..self.slots.len() {
            let s = &mut self.slots[slot];
            let Some(mailbox) = &s.mailbox else { continue };
            let wanted = match scope {
                Some(id) => id == s.provider.id(),
                None => !empty,
            };
            if !wanted {
                s.cached.clear();
                mailbox.state.lock().unwrap().request = None;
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
            self.post(slot, readings.clone());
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
        for (slot, s) in self.slots.iter().enumerate() {
            if scope.is_none_or(|id| id == s.provider.id()) {
                self.post(slot, readings.clone());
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
        let mut seen = Seen::default();
        out.retain(|i| seen.insert(&i.id));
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
            s.provider.query(&empty, &mut out);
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
    loop {
        let (generation, readings) = {
            let mut p = mailbox.state.lock().unwrap();
            loop {
                if let Some(q) = p.request.take() {
                    break q;
                }
                let (next, wait) = mailbox.signal.wait_timeout(p, platform::IDLE).unwrap();
                p = next;
                if wait.timed_out() && p.request.is_none() {
                    p.served = false;
                    return;
                }
            }
        };
        let mut items = Vec::new();
        ask_all(&*provider, &readings, &mut items);
        deliver(Batch { slot, generation, items });
    }
}
