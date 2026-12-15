//! Typed payloads corresponding to PHP's `Resend\Laravel\Events`.

use std::collections::BTreeMap;

use serde_json::Value;

macro_rules! webhook_events {
    ($($event:ident => $kind:literal),+ $(,)?) => {
        $(
            #[doc = concat!("The `", $kind, "` event, matching PHP's `Resend\\Laravel\\Events\\", stringify!($event), "`.")]
            #[derive(Debug, Clone, PartialEq)]
            pub struct $event {
                /// The original decoded JSON object, matching PHP's event payload.
                pub payload: Value,
                /// The Svix headers forwarded by PHP's webhook controller.
                pub headers: BTreeMap<String, String>,
            }

            impl $event {
                /// The event type from the webhook's `type` field.
                pub const EVENT_TYPE: &'static str = $kind;

                /// Returns the `svix-id` supplied to the PHP event, for example `msg_example`.
                pub fn svix_id(&self) -> Option<&str> {
                    self.headers.get("svix-id").map(String::as_str)
                }
            }
        )+

        pub(crate) async fn dispatch(payload: Value, headers: BTreeMap<String, String>) -> laravel::Result<bool> {
            match payload.get("type").and_then(Value::as_str) {
                $(Some($event::EVENT_TYPE) => laravel::event::dispatch($event { payload, headers }).await?,)+
                _ => return Ok(false),
            }
            Ok(true)
        }
    };
}

webhook_events! {
    ContactCreated => "contact.created",
    ContactDeleted => "contact.deleted",
    ContactTopicsUpdated => "contact.topics.updated",
    ContactUpdated => "contact.updated",
    DomainCreated => "domain.created",
    DomainDeleted => "domain.deleted",
    DomainUpdated => "domain.updated",
    EmailBounced => "email.bounced",
    EmailClicked => "email.clicked",
    EmailComplained => "email.complained",
    EmailDelivered => "email.delivered",
    EmailDeliveryDelayed => "email.delivery_delayed",
    EmailFailed => "email.failed",
    EmailOpened => "email.opened",
    EmailReceived => "email.received",
    EmailScheduled => "email.scheduled",
    EmailSent => "email.sent",
    EmailSuppressed => "email.suppressed",
    InboxCreated => "inbox.created",
    InboxDeleted => "inbox.deleted",
    InboxDraftCreated => "inbox.draft.created",
    InboxDraftDeleted => "inbox.draft.deleted",
    InboxDraftSent => "inbox.draft.sent",
    InboxDraftUpdated => "inbox.draft.updated",
    InboxEmailReceived => "inbox.email.received",
    InboxEmailSent => "inbox.email.sent",
    InboxThreadAssigned => "inbox.thread.assigned",
    InboxThreadCreated => "inbox.thread.created",
    InboxThreadFolderUpdated => "inbox.thread.folder.updated",
    InboxThreadLabelsUpdated => "inbox.thread.labels.updated",
    InboxThreadUnassigned => "inbox.thread.unassigned",
    InboxUpdated => "inbox.updated",
    SuppressionAdded => "suppression.added",
    SuppressionRemoved => "suppression.removed",
    TopicCreated => "topic.created",
    TopicDeleted => "topic.deleted",
    TopicUpdated => "topic.updated",
}
