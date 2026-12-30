//! The tools the arguments name, as the civilization has them now.
//!
//! The rules:
//!
//! 1. **Only what is named is asked for**, an [`Entry`] at a time. The
//!    tools named, and tags, are each a list of exactly those. An agent's tools are those of its
//!    template and those attached to it, which its template and its
//!    record say, and then a list of exactly those: the civilization
//!    lists the tools of an agent by its name alone, which it may not
//!    have.
//! 2. **An empty filter is never sent**: to the civilization it is every
//!    tool. No tags and no tools named are no entry, and an agent of no
//!    tools is answered with none here.
//! 3. **A reach is watched**: its lists stay open, and it changes as
//!    they do, until it is let go of.
//! 4. **An entry the authorizer refuses reaches nothing**, and is not
//!    asked for again by this reach. Any other failure is tried again
//!    after [`AGAIN`], and what the entry reached stands until then.
//! 5. **A tool named itself is reached whatever is listed**: no list
//!    says more of whether it may be opened.

use std::collections::{BTreeSet, HashMap};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use diverge_sdk::civilization::endpoints::tools::list::client::request::Filter;
use diverge_sdk::civilization::key::exact;
use futures_util::{Stream, StreamExt as _};
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::arguments::Only;
use crate::door::Listed;
use crate::link::Tool;

/// What is asked for apart from the rest: rule 1.
#[derive(Debug, Clone)]
enum Entry {
    /// Every tool one agent has.
    Agent(exact::Agent),
    /// These tools: never none.
    Tools(Vec<exact::Tool>),
    /// The tools that carry any one of these tags: never none.
    Tags(Vec<String>),
}

/// What `only` asks for, for the Frontend of the agent `own`: rule 2.
fn entries(only: &Only, own: &exact::Agent) -> Vec<Entry> {
    let mut agents: Vec<&exact::Agent> = Vec::new();
    for agent in only.itself.then_some(own).into_iter().chain(&only.agents) {
        if !agents.contains(&agent) {
            agents.push(agent);
        }
    }
    let instance = only.instance_scoped.iter().map(|tool| exact::Tool { template: tool.template.clone(), owner: exact::Owner::Agent(tool.owner.clone()) });
    let template = only.template_scoped.iter().map(|template| exact::Tool { template: template.clone(), owner: exact::Owner::Template });
    let tools: Vec<exact::Tool> = instance.chain(template).collect();
    let mut entries: Vec<Entry> = agents.into_iter().cloned().map(Entry::Agent).collect();
    if !tools.is_empty() {
        entries.push(Entry::Tools(tools));
    }
    if !only.tags.is_empty() {
        entries.push(Entry::Tags(only.tags.clone()));
    }
    entries
}

/// How long after a failure an entry is asked for again: rule 4.
const AGAIN: Duration = Duration::from_secs(5);

/// What a list the civilization keeps open says.
#[derive(Debug, Clone)]
pub enum Said<T> {
    /// One that matches, new or changed.
    Is(T),
    /// One that matches no more.
    Gone(T),
    /// All that matched has been said.
    Whole,
    /// The authorizer refused it, and why.
    Refused(String),
    /// It failed, and why.
    Failed(String),
}

/// Such a list, to its end.
pub type Saying<T> = Pin<Box<dyn Stream<Item = Said<T>> + Send>>;

/// Why an answer was not had: refused, or failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Not {
    Refused(String),
    Failed(String),
}

/// Where a reach asks: the civilization, or a test.
pub trait Source: Send + Sync + 'static {
    /// The tools `filter` passes, watched.
    fn tools(&self, filter: Filter) -> impl Future<Output = Result<Saying<Listed>, Not>> + Send;
    /// The templates of the tools attached to `agent`, watched.
    fn attached(&self, agent: exact::Agent) -> impl Future<Output = Result<Saying<BTreeSet<String>>, Not>> + Send;
    /// The templates of the tools of the agent template `id`.
    fn template(&self, id: String) -> impl Future<Output = Result<BTreeSet<String>, Not>> + Send;
}

/// What one entry has come to.
#[derive(Debug, Clone, Default)]
struct Found {
    /// The tools it reaches.
    tools: HashMap<Tool, Listed>,
    /// Whether it has been answered at all.
    answered: bool,
    /// Why it was not answered, the last time it was asked for.
    trouble: Option<String>,
}

/// The tools the arguments reach. Letting go of it closes its lists.
pub struct Reach {
    named: Vec<Tool>,
    found: watch::Sender<Vec<Found>>,
    /// The lists, each followed; ended with it.
    _following: JoinSet<()>,
}

/// What all entries came to: the tools, and why any entry was not
/// answered.
#[derive(Debug, Clone, Default)]
pub struct Whole {
    pub tools: Vec<Listed>,
    pub trouble: Vec<String>,
}

/// A tool named once and for all, as a link names it.
fn tool(key: &exact::Tool) -> Tool {
    let agent = match &key.owner {
        exact::Owner::Agent(agent) => Some((agent.template.clone(), agent.index)),
        exact::Owner::Template => None,
    };
    Tool { template: key.template.clone(), agent }
}

impl Reach {
    /// Follow what `only` names, for the Frontend of the agent `own`.
    pub fn followed(source: Arc<impl Source>, only: &Only, own: &exact::Agent) -> Reach {
        let entries = entries(only, own);
        let found = watch::Sender::new(vec![Found::default(); entries.len()]);
        let mut following = JoinSet::new();
        for (at, entry) in entries.iter().cloned().enumerate() {
            let place = Place { found: found.clone(), at };
            let source = Arc::clone(&source);
            following.spawn(async move {
                loop {
                    let not = match &entry {
                        Entry::Agent(agent) => agents(&*source, agent, &place).await,
                        Entry::Tools(tools) => listed(&*source, Filter { tools: tools.clone(), ..Filter::default() }, &place).await,
                        Entry::Tags(tags) => listed(&*source, Filter { any_tags: tags.clone(), ..Filter::default() }, &place).await,
                    };
                    // Rule 4.
                    match not {
                        Not::Refused(why) => return place.set(|found| *found = Found { tools: HashMap::new(), answered: true, trouble: Some(why) }),
                        Not::Failed(why) => place.set(|found| (found.answered, found.trouble) = (true, Some(why))),
                    }
                    tokio::time::sleep(AGAIN).await;
                }
            });
        }
        let named = entries.iter().filter_map(|entry| if let Entry::Tools(tools) = entry { Some(tools) } else { None }).flatten().map(tool).collect();
        Reach { named, found, _following: following }
    }

    /// Whether `wanted` is reached, once that is known: or why not.
    pub async fn reaches(&self, wanted: &Tool) -> Result<(), String> {
        let has = |all: &Vec<Found>| all.iter().any(|found| found.tools.contains_key(wanted));
        // Rule 5.
        if self.named.contains(wanted) {
            return Ok(());
        }
        let mut found = self.found.subscribe();
        let Ok(all) = found.wait_for(|all| has(all) || all.iter().all(|found| found.answered)).await else { return Err("the tools could not be followed".to_string()) };
        if has(&all) { Ok(()) } else { Err(unreached(&all)) }
    }

    /// Wait until `wanted`, which was reached, is not: and why.
    pub async fn lost(&self, wanted: &Tool) -> String {
        if self.named.contains(wanted) {
            return std::future::pending().await;
        }
        let mut found = self.found.subscribe();
        let why = found.wait_for(|all| !all.iter().any(|found| found.tools.contains_key(wanted))).await.map(|all| unreached(&all));
        match why {
            Ok(why) => why,
            Err(_) => std::future::pending().await,
        }
    }

    /// Every tool reached, once every entry was answered.
    pub async fn whole(&self) -> Whole {
        let mut found = self.found.subscribe();
        let Ok(all) = found.wait_for(|all| all.iter().all(|found| found.answered)).await else { return Whole::default() };
        let tools: HashMap<&Tool, &Listed> = all.iter().flat_map(|found| &found.tools).collect();
        Whole { tools: tools.into_values().cloned().collect(), trouble: trouble(&all) }
    }
}

/// Why any entry was not answered, each said once.
fn trouble(all: &[Found]) -> Vec<String> {
    let said: BTreeSet<&String> = all.iter().filter_map(|found| found.trouble.as_ref()).collect();
    said.into_iter().cloned().collect()
}

/// Why a tool is not reached.
fn unreached(all: &[Found]) -> String {
    let mut why = "it is not one of the tools this Frontend's template lets you open".to_string();
    let trouble = trouble(all);
    if !trouble.is_empty() {
        why = format!("{why}, as far as is known: {}", trouble.join("; "));
    }
    why
}

/// Where one entry's findings go.
struct Place {
    found: watch::Sender<Vec<Found>>,
    at: usize,
}

impl Place {
    fn set(&self, change: impl FnOnce(&mut Found)) {
        self.found.send_modify(|all| change(&mut all[self.at]));
    }

    fn whole(&self, tools: HashMap<Tool, Listed>) {
        self.set(|found| *found = Found { tools, answered: true, trouble: None });
    }
}

/// One list of tools, and what it has said while it is not whole.
struct Listing {
    saying: Saying<Listed>,
    before: Option<HashMap<Tool, Listed>>,
}

impl Listing {
    fn of(saying: Saying<Listed>) -> Listing {
        Listing { saying, before: Some(HashMap::new()) }
    }

    /// Hear one thing it says: or why it says no more.
    async fn heard(&mut self) -> Result<Said<Listed>, Not> {
        match self.saying.next().await {
            Some(Said::Refused(why)) => Err(Not::Refused(why)),
            Some(Said::Failed(why)) => Err(Not::Failed(why)),
            None => Err(Not::Failed("the civilization ended its list of tools".to_string())),
            Some(said) => Ok(said),
        }
    }

    /// Put what was heard where it goes.
    fn put(&mut self, said: Said<Listed>, place: &Place) {
        match (said, &mut self.before) {
            (Said::Is(listed), Some(before)) => drop(before.insert(listed.tool.clone(), listed)),
            (Said::Gone(listed), Some(before)) => drop(before.remove(&listed.tool)),
            (Said::Is(listed), None) => place.set(|found| drop(found.tools.insert(listed.tool.clone(), listed))),
            (Said::Gone(listed), None) => place.set(|found| drop(found.tools.remove(&listed.tool))),
            (Said::Whole, before) => {
                if let Some(tools) = before.take() {
                    place.whole(tools);
                }
            }
            (Said::Refused(_) | Said::Failed(_), _) => {}
        }
    }
}

/// Follow the tools `filter` passes, until they cannot be: why.
async fn listed(source: &impl Source, filter: Filter, place: &Place) -> Not {
    let followed = async {
        let mut listing = Listing::of(source.tools(filter).await?);
        loop {
            let said = listing.heard().await?;
            listing.put(said, place);
        }
    };
    let ended: Result<std::convert::Infallible, Not> = followed.await;
    match ended {
        Err(not) => not,
    }
}

/// Follow the tools `agent` has, until they cannot be: why. Rules 1 and 2.
async fn agents(source: &impl Source, agent: &exact::Agent, place: &Place) -> Not {
    let followed = async {
        let mut attached = source.attached(agent.clone()).await?;
        let mut of_template: Option<BTreeSet<String>> = None;
        // The templates of the tools it has, and the list of those tools.
        let mut has: Option<BTreeSet<String>> = None;
        let mut listing: Option<Listing> = None;
        loop {
            tokio::select! {
                said = attached.next() => {
                    let now = match said {
                        Some(Said::Is(mut now)) => {
                            if of_template.is_none() {
                                of_template = Some(source.template(agent.template.clone()).await?);
                            }
                            now.extend(of_template.iter().flatten().cloned());
                            now
                        }
                        // Deleted, or never there: it has none.
                        Some(Said::Gone(_)) => BTreeSet::new(),
                        Some(Said::Whole) if has.is_none() => BTreeSet::new(),
                        Some(Said::Whole) => continue,
                        Some(Said::Refused(why)) => return Err(Not::Refused(why)),
                        Some(Said::Failed(why)) => return Err(Not::Failed(why)),
                        None => return Err(Not::Failed("the civilization ended what it said of an agent".to_string())),
                    };
                    if has.as_ref() == Some(&now) {
                        continue;
                    }
                    // What it no longer has is gone at once, and not when the new list is whole.
                    place.set(|found| found.tools.retain(|tool, _| now.contains(&tool.template)));
                    listing = None;
                    if now.is_empty() {
                        // Rule 2.
                        place.whole(HashMap::new());
                    } else {
                        // Each is the agent's own or shared, as its image says: one of the two is there.
                        let tools = now.iter().flat_map(|template| [exact::Owner::Agent(agent.clone()), exact::Owner::Template].map(|owner| exact::Tool { template: template.clone(), owner })).collect();
                        listing = Some(Listing::of(source.tools(Filter { tools, ..Filter::default() }).await?));
                    }
                    has = Some(now);
                }
                said = async {
                    match listing.as_mut() {
                        Some(listing) => listing.heard().await,
                        None => std::future::pending().await,
                    }
                } => {
                    let said = said?;
                    if let Some(listing) = listing.as_mut() {
                        listing.put(said, place);
                    }
                }
            }
        }
    };
    let ended: Result<std::convert::Infallible, Not> = followed.await;
    match ended {
        Err(not) => not,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use tokio::sync::{Mutex, mpsc};

    use super::*;

    /// The civilization's part, played by a test: every request is kept,
    /// and each list is said by the test, in the order they were asked for.
    #[derive(Default)]
    struct Fake {
        asked: Mutex<Vec<Value>>,
        tools: Mutex<Vec<mpsc::UnboundedSender<Said<Listed>>>>,
        attached: Mutex<Vec<mpsc::UnboundedSender<Said<BTreeSet<String>>>>>,
        refusing: Mutex<Option<Not>>,
    }

    fn saying<T: Send + 'static>() -> (mpsc::UnboundedSender<Said<T>>, Saying<T>) {
        let (say, mut said) = mpsc::unbounded_channel();
        (say, Box::pin(futures_util::stream::poll_fn(move |context| said.poll_recv(context))))
    }

    impl Source for Fake {
        async fn tools(&self, filter: Filter) -> Result<Saying<Listed>, Not> {
            self.asked.lock().await.push(serde_json::to_value(&filter).expect("JSON"));
            if let Some(not) = self.refusing.lock().await.clone() {
                return Err(not);
            }
            let (say, said) = saying();
            self.tools.lock().await.push(say);
            Ok(said)
        }

        async fn attached(&self, agent: exact::Agent) -> Result<Saying<BTreeSet<String>>, Not> {
            self.asked.lock().await.push(json!({ "record": agent }));
            let (say, said) = saying();
            self.attached.lock().await.push(say);
            Ok(said)
        }

        async fn template(&self, id: String) -> Result<BTreeSet<String>, Not> {
            self.asked.lock().await.push(json!({ "template": id }));
            Ok(templates(&["bb"]))
        }
    }

    fn templates(all: &[&str]) -> BTreeSet<String> {
        all.iter().map(ToString::to_string).collect()
    }

    fn shared(template: &str) -> Tool {
        Tool { template: template.to_string(), agent: None }
    }

    fn found(tool: &Tool) -> Listed {
        Listed { tool: tool.clone(), name: None, image: None, deployed: false }
    }

    fn follow(fake: &Arc<Fake>, tools: Value) -> Reach {
        let mut only = json!({ "self": false, "agents": [], "tags": [], "instance_scoped": [], "template_scoped": [] });
        only.as_object_mut().expect("an object").extend(tools.as_object().expect("an object").clone());
        Reach::followed(Arc::clone(fake), &serde_json::from_value(only).expect("the arguments"), &exact::Agent { template: "9f2c".to_string(), index: 2 })
    }

    /// Wait for the `count`th list of `all`, and take the way to say it.
    async fn nth<T>(all: &Mutex<Vec<mpsc::UnboundedSender<Said<T>>>>, count: usize) -> mpsc::UnboundedSender<Said<T>> {
        loop {
            if let Some(say) = all.lock().await.get(count) {
                return say.clone();
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    }

    async fn names(reach: &Reach) -> Vec<String> {
        let mut all: Vec<String> = reach.whole().await.tools.into_iter().map(|listed| listed.tool.template).collect();
        all.sort();
        all
    }

    #[tokio::test(start_paused = true)]
    async fn tags_and_tools_ask_for_exactly_themselves() {
        let fake = Arc::new(Fake::default());
        let reach = follow(&fake, json!({ "tags": ["a", "b"] }));
        let say = nth(&fake.tools, 0).await;
        say.send(Said::Is(found(&shared("aa")))).expect("said");
        say.send(Said::Whole).expect("said");
        assert!(reach.reaches(&shared("aa")).await.is_ok());
        assert!(reach.reaches(&shared("cc")).await.expect_err("not one").contains("not one of the tools"));
        // Untagged, it is lost at once.
        say.send(Said::Gone(found(&shared("aa")))).expect("said");
        assert!(reach.lost(&shared("aa")).await.contains("not one of the tools"));
        let named = follow(&fake, json!({ "template_scoped": ["cc"], "instance_scoped": [{ "template": "dd", "owner": { "template": "9f2c", "index": 1 } }] }));
        let _say = nth(&fake.tools, 1).await;
        assert!(named.reaches(&shared("cc")).await.is_ok(), "named itself, it waits for no list");
        assert!(named.reaches(&Tool { template: "dd".to_string(), agent: Some(("9f2c".to_string(), 1)) }).await.is_ok());
        let tools = json!([{ "template": "dd", "owner": { "agent": { "template": "9f2c", "index": 1 } } }, { "template": "cc", "owner": "template" }]);
        assert_eq!(*fake.asked.lock().await, [json!({ "any_tags": ["a", "b"] }), json!({ "tools": tools })]);
    }

    #[tokio::test(start_paused = true)]
    async fn self_is_the_tools_of_its_agent_attached_or_of_its_template() {
        let fake = Arc::new(Fake::default());
        let reach = follow(&fake, json!({ "self": true, "agents": [{ "template": "9f2c", "index": 2 }] }));
        // Named twice, it is asked for once.
        let record = nth(&fake.attached, 0).await;
        record.send(Said::Is(templates(&["aa"]))).expect("said");
        record.send(Said::Whole).expect("said");
        let own = Tool { template: "aa".to_string(), agent: Some(("9f2c".to_string(), 2)) };
        let first = nth(&fake.tools, 0).await;
        for tool in [&own, &shared("bb")] {
            first.send(Said::Is(found(tool))).expect("said");
        }
        first.send(Said::Whole).expect("said");
        assert_eq!(names(&reach).await, ["aa", "bb"]);
        // The record said again, the same: nothing more is asked.
        record.send(Said::Is(templates(&["aa"]))).expect("said");
        // Detached, `aa` is lost before the new list is whole, and `bb` is not.
        record.send(Said::Is(templates(&[]))).expect("said");
        reach.lost(&own).await;
        assert!(reach.reaches(&shared("bb")).await.is_ok());
        nth(&fake.tools, 1).await;
        let owner = json!({ "agent": { "template": "9f2c", "index": 2 } });
        let both = |templates: &[&str]| -> Vec<Value> { templates.iter().flat_map(|template| [json!({ "template": template, "owner": owner }), json!({ "template": template, "owner": "template" })]).collect() };
        assert_eq!(*fake.asked.lock().await, [json!({ "record": { "template": "9f2c", "index": 2 } }), json!({ "template": "9f2c" }), json!({ "tools": both(&["aa", "bb"]) }), json!({ "tools": both(&["bb"]) })]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_agent_with_no_tools_asks_for_none_and_never_for_every_tool() {
        let fake = Arc::new(Fake::default());
        let reach = follow(&fake, json!({ "agents": [{ "template": "dead", "index": 1 }] }));
        // An agent that is not there: its list is whole at once.
        nth(&fake.attached, 0).await.send(Said::Whole).expect("said");
        assert!(names(&reach).await.is_empty());
        assert!(reach.whole().await.trouble.is_empty());
        assert_eq!(*fake.asked.lock().await, [json!({ "record": { "template": "dead", "index": 1 } })]);
        // And nothing named asks for nothing.
        assert!(names(&follow(&fake, json!({}))).await.is_empty());
        assert_eq!(fake.asked.lock().await.len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_is_final_and_a_failure_is_not() {
        let fake = Arc::new(Fake::default());
        let reach = follow(&fake, json!({ "tags": ["a"] }));
        let say = nth(&fake.tools, 0).await;
        say.send(Said::Is(found(&shared("aa")))).expect("said");
        say.send(Said::Whole).expect("said");
        assert_eq!(names(&reach).await, ["aa"]);
        // Failed: what it reached stands, and it is asked for again.
        say.send(Said::Failed("lost".to_string())).expect("said");
        let say = nth(&fake.tools, 1).await;
        assert!(reach.reaches(&shared("aa")).await.is_ok());
        // Refused: it reaches nothing, says why, and is not asked for again.
        say.send(Said::Refused("not on Sundays".to_string())).expect("said");
        assert!(reach.lost(&shared("aa")).await.contains("not on Sundays"));
        tokio::time::sleep(AGAIN * 10).await;
        assert_eq!(fake.asked.lock().await.len(), 2);
        assert_eq!(reach.whole().await.trouble, ["not on Sundays"]);
        // One that never answered is said to have failed, and is not waited for.
        *fake.refusing.lock().await = Some(Not::Failed("down".to_string()));
        let reach = follow(&fake, json!({ "tags": ["a"] }));
        assert!(reach.reaches(&shared("aa")).await.expect_err("unknown").contains("down"));
    }
}
