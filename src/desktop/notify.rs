use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;

use super::views::notifications::{lines, unseen, PATH};
use crate::cli::client::Client;

const EVERY: Duration = Duration::from_secs(30);
const BURST: usize = 3;

pub async fn watch(client: Arc<Client>) {
    if !system::bundled() {
        return;
    }
    system::authorize();
    let (mut seen, mut etag) = (None, None);
    loop {
        let (status, result, tag) =
            client.request_cached(reqwest::Method::GET, PATH, Value::Null, etag.as_deref()).await;
        match (status, result) {
            (401, _) => return,
            (200, Ok(data)) => {
                let (top, posts) = announce(&data, seen);
                seen = Some(top);
                etag = tag;
                for (id, thread, title, body) in posts {
                    system::post(&id, thread.as_deref(), &title, &body);
                }
            }
            _ => {}
        }
        tokio::time::sleep(EVERY).await;
    }
}

type Post = (String, Option<String>, String, String);

fn announce(data: &Value, seen: Option<i64>) -> (i64, Vec<Post>) {
    let list = data.get("items").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    let top = list.iter().filter_map(|n| n.get("id").and_then(Value::as_i64)).max().unwrap_or(0);
    let Some(seen) = seen else { return (top, Vec::new()) };
    let new = unseen(list, seen);
    if new.len() > BURST {
        let title = format!("{} new notifications", new.len());
        return (top.max(seen), vec![(format!("loop-burst-{top}"), None, title, "Open Loop to see them.".into())]);
    }
    let posts = new
        .iter()
        .rev()
        .filter_map(|n| {
            let id = n.get("id").and_then(Value::as_i64)?;
            let thread = n.get("taskId").and_then(Value::as_str).map(str::to_owned);
            let (title, body) = lines(n);
            Some((ident(id), thread, title, body))
        })
        .collect();
    (top.max(seen), posts)
}

fn ident(id: i64) -> String {
    format!("loop-notification-{id}")
}

pub fn listen(ctx: egui::Context) {
    if system::bundled() {
        system::listen(ctx);
    }
}

pub fn withdraw(ids: &[i64]) {
    if system::bundled() {
        system::withdraw(&ids.iter().map(|&id| ident(id)).collect::<Vec<_>>());
    }
}

pub fn withdraw_all() {
    if system::bundled() {
        system::withdraw_all();
    }
}

#[cfg(target_os = "macos")]
mod system {
    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{define_class, msg_send, AnyThread, DefinedClass};
    use objc2_foundation::{NSArray, NSBundle, NSError, NSString};
    use objc2_user_notifications::{
        UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSound, UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "LoopNotificationDelegate"]
        #[ivars = egui::Context]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn clicked(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, done: &DynBlock<dyn Fn()>) {
                let task = response.notification().request().content().threadIdentifier().to_string();
                if !task.is_empty() {
                    crate::desktop::design::widgets::open_later(self.ivars(), task);
                }
                done.call(());
            }
        }
    );

    pub fn listen(ctx: egui::Context) {
        let delegate: Retained<Delegate> = unsafe { msg_send![super(Delegate::alloc().set_ivars(ctx)), init] };
        UNUserNotificationCenter::currentNotificationCenter().setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        std::mem::forget(delegate);
    }

    pub fn bundled() -> bool {
        NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    pub fn authorize() {
        let done = RcBlock::new(|_: Bool, _: *mut NSError| {});
        UNUserNotificationCenter::currentNotificationCenter().requestAuthorizationWithOptions_completionHandler(
            UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound | UNAuthorizationOptions::Badge,
            &done,
        );
    }

    pub fn post(id: &str, thread: Option<&str>, title: &str, body: &str) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        if let Some(thread) = thread {
            content.setThreadIdentifier(&NSString::from_str(thread));
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
    }

    pub fn withdraw(ids: &[String]) {
        let ids: Vec<_> = ids.iter().map(|id| NSString::from_str(id)).collect();
        UNUserNotificationCenter::currentNotificationCenter()
            .removeDeliveredNotificationsWithIdentifiers(&NSArray::from_retained_slice(&ids));
    }

    pub fn withdraw_all() {
        UNUserNotificationCenter::currentNotificationCenter().removeAllDeliveredNotifications();
    }
}

#[cfg(not(target_os = "macos"))]
mod system {
    pub fn bundled() -> bool {
        false
    }
    pub fn authorize() {}
    pub fn listen(_: egui::Context) {}
    pub fn post(_: &str, _: Option<&str>, _: &str, _: &str) {}
    pub fn withdraw(_: &[String]) {}
    pub fn withdraw_all() {}
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::announce;

    fn feed(ids: &[(i64, bool)]) -> serde_json::Value {
        let items: Vec<_> = ids
            .iter()
            .rev()
            .map(|&(id, unread)| json!({"id": id, "kind": "question", "actor": "Claude", "taskId": "t1", "taskTitle": "Fix login", "detail": "Which env?", "unread": unread}))
            .collect();
        json!({ "items": items })
    }

    #[test]
    fn announces_only_what_arrived_unread_after_the_first_look() {
        let (seen, posts) = announce(&feed(&[(1, true), (2, true)]), None);
        assert_eq!((seen, posts.len()), (2, 0));

        let (seen, posts) = announce(&feed(&[(1, true), (2, true), (3, true), (4, false)]), Some(seen));
        assert_eq!(seen, 4);
        assert_eq!(posts.len(), 1);
        let (id, thread, title, body) = &posts[0];
        assert_eq!(id, "loop-notification-3");
        assert_eq!(thread.as_deref(), Some("t1"));
        assert_eq!(title, "Claude has a question");
        assert_eq!(body, "Fix login \u{00B7} Which env?");

        let burst: Vec<_> = (5..=9).map(|id| (id, true)).collect();
        let (_, posts) = announce(&feed(&burst), Some(seen));
        assert_eq!(posts.len(), 1);
        assert_eq!(posts[0].2, "5 new notifications");
    }
}
