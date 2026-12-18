use super::testing::{repo, Rig};
use crate::api::details::DetailsIntent;
use crate::api::window::WindowIntent;
use crate::api::Client;
use crate::window;
use gitdash_core::{OpResult, Repo, Status};
use gitdash_rules::operation::receipt::Receipt;
use std::cell::RefCell;
use std::future::Future;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

#[test]
fn one_turn_is_one_patch_however_much_it_changes() {
    let rig = Rig::new();
    rig.turn(|ctx| {
        ctx.update(|state| state.operations.begin_run_report());
        ctx.update(|state| state.engine_log.clear());
        ctx.update(|state| state.operations.fail_run("x".to_string()));
    });
    rig.turn(|_| {});
    let patches = rig.sink.patches.lock().unwrap();
    assert_eq!(patches.len(), 1);
    assert_eq!((patches[0].revision, patches[0].changes.len()), (2, 2));
}

#[test]
fn timers_fire_in_order_and_not_before_their_time() {
    let rig = Rig::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    for seconds in [3, 1, 2, 1] {
        let seen = seen.clone();
        rig.start(|ctx| async move {
            ctx.sleep(Duration::from_secs(seconds)).await;
            seen.borrow_mut().push(seconds);
        });
    }
    rig.advance(Duration::from_millis(999));
    assert_eq!(*seen.borrow(), [0; 0]);
    rig.advance(Duration::from_millis(1));
    assert_eq!(*seen.borrow(), [1, 1]);
    rig.advance(Duration::from_secs(5));
    assert_eq!(*seen.borrow(), [1, 1, 2, 3]);
}

struct Unpark(std::thread::Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

fn wait<T>(future: impl Future<Output = T>) -> T {
    let mut future = Box::pin(future);
    let waker = Waker::from(Arc::new(Unpark(std::thread::current())));
    loop {
        match future.as_mut().poll(&mut Context::from_waker(&waker)) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park_timeout(Duration::from_secs(5)),
        }
    }
}

/// The only test with the real threads: everything else about them is the rig's to check.
#[test]
fn a_running_client_answers_after_its_patch_and_saves_before_it_stops() {
    let parts = Rig::new();
    let ports = parts.ctx().ports().clone();
    // The answer for the scan it starts with.
    parts.engine.prints("[]");
    let client = Client::start(ports, parts.sink.clone());

    let page = wait(client.attach()).unwrap();
    let patches = parts.sink.patches.lock().unwrap();
    let attached = patches.iter().find(|patch| patch.revision == page.revision);
    assert!(attached.is_some_and(|patch| patch.complete));
    drop(patches);

    client.send(DetailsIntent::SetDockHeight { height: 9 });
    client.stop();
    let file = parts.storage.file.lock().unwrap().clone();
    assert!(file.unwrap().unwrap().contains("\"dockHeight\": 9"));
    assert!(wait(client.attach()).is_err());
}

#[test]
fn a_batch_that_goes_well_does_not_make_the_list_again_for_each_repository() {
    let rig = Rig::with_repos(&[repo("a"), repo("b"), repo("c")]);
    let built = || rig.ctx().read(|state| state.derived.listings_built);
    let receipt = |name: &str, status| {
        let result = OpResult::new(&format!("/code/{name}"), name, status, "");
        Receipt::from(&result)
    };
    let before = built();
    for name in ["a", "b", "c"] {
        let receipt = receipt(name, Status::Pushed);
        rig.turn(|ctx| ctx.update(|state| state.operations.receipts.record(receipt)));
    }
    assert_eq!(built(), before);

    // The list can be narrowed to problems, so it depends on those.
    let failed = receipt("a", Status::Failed);
    rig.turn(|ctx| ctx.update(|state| state.operations.receipts.record(failed)));
    assert_eq!(built(), before + 1);
}

#[test]
fn rows_say_how_long_ago_again_while_somebody_can_see_them() {
    let rig = Rig::with_repos(&[Repo {
        last_commit: 1_700_000_000,
        ..repo("a")
    }]);
    rig.start(window::keep_times_fresh);
    let row = || format!("{:?}", rig.seen().rows["/code/a"]);
    let at_first = row();
    rig.advance(Duration::from_secs(20 * 60));
    let later = row();
    assert_ne!(at_first, later);

    rig.run(WindowIntent::SetWindowVisible { on: false });
    rig.sink.take();
    rig.advance(Duration::from_secs(20 * 60));
    assert_eq!(row(), later);
    assert!(rig.sink.take().is_empty());
}
