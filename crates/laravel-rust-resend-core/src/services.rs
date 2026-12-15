use reqwest::Method;
use serde::Serialize;
use serde_json::Value;

use crate::{ResendClient, ResendError, WebhookHeaders, WebhookSignature, client::id_segment, models::*};

macro_rules! services {
    ( $($name:ident -> $handle:ident : $php:literal),+ $(,)?) => {
        $(
            #[doc = concat!("Handle for PHP's `Resend\\Service\\", $php, "`.")]
            #[derive(Clone, Copy)]
            pub struct $handle<'a>(&'a ResendClient);
        )+
        impl ResendClient {
            $(
                #[doc = concat!("Accesses PHP's `Resend\\Service\\", $php, "` service.")]
                pub fn $name(&self) -> $handle<'_> {
                    $handle(self)
                }
            )+
        }
    };
}

services!(
    emails -> Emails: "Email",
    batch -> Batch: "Batch",
    domains -> Domains: "Domain",
    api_keys -> ApiKeys: "ApiKey",
    audiences -> Audiences: "Audience",
    contacts -> Contacts: "Contact",
    contact_properties -> ContactProperties: "ContactProperty",
    segments -> Segments: "Segment",
    topics -> Topics: "Topic",
    broadcasts -> Broadcasts: "Broadcast",
    templates -> Templates: "Template",
    webhooks -> Webhooks: "Webhook",
    automations -> Automations: "Automation",
    events -> Events: "Event",
    inboxes -> Inboxes: "Inbox",
    logs -> Logs: "Log",
    suppressions -> Suppressions: "Suppression",
    usage -> Usage: "Usage",
);

macro_rules! subservices {
    ($parent:ident; $($name:ident -> $handle:ident : $php:literal),+ $(,)?) => {
        $(
            #[doc = concat!("Handle for PHP's `Resend\\Service\\", $php, "`.")]
            #[derive(Clone, Copy)]
            pub struct $handle<'a>(&'a ResendClient);
        )+
        impl<'a> $parent<'a> {
            $(
                #[doc = concat!("Accesses PHP's `Resend\\Service\\", $php, "` service.")]
                pub fn $name(&self) -> $handle<'a> {
                    $handle(self.0)
                }
            )+
        }
    };
}

subservices!(Emails; attachments -> EmailAttachments: "Emails\\Attachment", receiving -> Receiving: "Emails\\Receiving");
subservices!(Receiving; attachments -> ReceivingAttachments: "Emails\\Receiving\\Attachment");
subservices!(Domains; claims -> DomainClaims: "Domains\\Claim", forge -> DomainForge: "Domains\\Forge");
subservices!(Contacts; imports -> ContactImports: "Contacts\\Import", segments -> ContactSegments: "Contacts\\Segment", topics -> ContactTopics: "Contacts\\Topic");
subservices!(Broadcasts; clicked_links -> ClickedLinks: "Broadcasts\\ClickedLink");
subservices!(Webhooks; events -> WebhookEvents: "Webhooks\\Event");
subservices!(WebhookEvents; attempts -> WebhookEventAttempts: "Webhooks\\EventAttempt");
subservices!(Automations; runs -> AutomationRuns: "Automations\\Run");
subservices!(Inboxes; agent -> InboxAgent: "Inboxes\\Agent", drafts -> InboxDrafts: "Inboxes\\Draft", labels -> InboxLabels: "Inboxes\\Label", threads -> InboxThreads: "Inboxes\\Thread");
subservices!(InboxThreads; emails -> ThreadEmails: "Inboxes\\Threads\\Email", labels -> ThreadLabels: "Inboxes\\Threads\\Label");
subservices!(Suppressions; batch -> SuppressionBatch: "Suppressions\\Batch");

macro_rules! segment {
    (($id:ident, $resource:expr)) => {
        id_segment($id, $resource, false)?.as_str()
    };
    ( (inbox: $id:ident) ) => {
        id_segment($id, "inboxes", true)?.as_str()
    };
    ($literal:literal) => {
        $literal
    };
}

macro_rules! path {
    ($($segment:tt),+ $(,)?) => { &[$(segment!($segment)),+].join("/") };
}

macro_rules! read {
    ($php:expr, $name:ident($($id:ident),*) $method:ident [$($path:tt),+]) => {
        #[doc = concat!("Calls PHP's `Resend\\Service\\", $php, "` equivalent.")]
        pub async fn $name(&self, $($id: &str),*) -> Result<Value, ResendError> {
            self.0.read(Method::$method, path!($($path),+)).await
        }
    };
}

macro_rules! list {
    ($php:expr, $name:ident($($id:ident),*) [$($path:tt),+] $(, $extra:literal)*) => {
        #[doc = concat!("Calls PHP's `Resend\\Service\\", $php, "` equivalent with list filters.")]
        pub async fn $name(&self, $($id: &str,)* options: &ListOptions) -> Result<Value, ResendError> {
            self.0.list(path!($($path),+), options, &[$($extra),*]).await
        }
    };
}

macro_rules! write {
    ($php:expr, $name:ident($($id:ident),*) $method:ident [$($path:tt),+] : $data:ty) => {
        #[doc = concat!("Calls PHP's `Resend\\Service\\", $php, "` equivalent.")]
        pub async fn $name(&self, $($id: &str,)* data: &$data) -> Result<Value, ResendError> {
            self.0.write(Method::$method, path!($($path),+), data, None).await
        }
    };
    ($php:expr, $name:ident($($id:ident),*) $method:ident [$($path:tt),+] : $data:ty, options) => {
        #[doc = concat!("Calls PHP's `Resend\\Service\\", $php, "` equivalent with write options.")]
        pub async fn $name(&self, $($id: &str,)* data: &$data, options: &SendEmailOptions) -> Result<Value, ResendError> {
            self.0.write(Method::$method, path!($($path),+), data, Some(options)).await
        }
    };
}

macro_rules! action {
    ($php:expr, $name:ident($($id:ident),*) [$($path:tt),+]) => {
        #[doc = concat!("Calls PHP's `Resend\\Service\\", $php, "` equivalent.")]
        pub async fn $name(&self, $($id: &str),*) -> Result<Value, ResendError> {
            self.0.empty_post(path!($($path),+)).await
        }
    };
}

macro_rules! crud {
    ($handle:ident, $php:literal, $path:literal, $create:ty, $update:ty) => {
        impl $handle<'_> {
            write!(concat!($php, "::create()"), create() POST [$path]: $create);
            read!(concat!($php, "::get()"), get(id) GET [$path, (id, $path)]);
            list!(concat!($php, "::list()"), list() [$path]);
            write!(concat!($php, "::update()"), update(id) PATCH [$path, (id, $path)]: $update);
            read!(concat!($php, "::remove()"), remove(id) DELETE [$path, (id, $path)]);
        }
    };
}

impl Emails<'_> {
    /// Sends an email via PHP's `Resend\Service\Email::send()` equivalent.
    pub async fn send(
        &self,
        request: &SendEmailRequest,
        options: &SendEmailOptions,
    ) -> Result<Value, ResendError> {
        self.create(request, options).await
    }

    write!("Email::create()", create() POST ["emails"]: SendEmailRequest, options);
    read!("Email::get()", get(id) GET ["emails", (id, "emails")]);
    list!("Email::list()", list()["emails"]);
    write!("Email::update()", update(id) PATCH ["emails", (id, "emails")]: UpdateEmailRequest);
    action!("Email::cancel()", cancel(id) ["emails", (id, "emails"), "cancel"]);
    write!("Email::share()", share(id) POST ["emails", (id, "emails"), "share"]: impl Serialize);

    /// Retrieves delivery metrics as PHP's `Resend\Service\Email::metrics()` does.
    pub async fn metrics(&self, options: &MetricsOptions) -> Result<Value, ResendError> {
        self.0.query("emails/metrics", options.query()?).await
    }
}

impl EmailAttachments<'_> {
    read!("Emails\\Attachment::get()", get(email, id) GET ["emails", (email, "emails"), "attachments", (id, "attachments")]);
    list!("Emails\\Attachment::list()", list(email) ["emails", (email, "emails"), "attachments"]);
}

impl Receiving<'_> {
    read!("Emails\\Receiving::get()", get(id) GET ["emails", "receiving", (id, "emails/receiving")]);
    list!("Emails\\Receiving::list()", list() ["emails", "receiving"], "to", "start_date", "end_date");
}

impl ReceivingAttachments<'_> {
    read!("Emails\\Receiving\\Attachment::get()", get(email, id) GET ["emails", "receiving", (email, "emails/receiving"), "attachments", (id, "attachments")]);
    list!("Emails\\Receiving\\Attachment::list()", list(email) ["emails", "receiving", (email, "emails/receiving"), "attachments"]);
}

impl Batch<'_> {
    /// Sends a batch as PHP's `Resend\Service\Batch::send()` does.
    pub async fn send(
        &self,
        emails: &[SendEmailRequest],
        options: &BatchOptions,
    ) -> Result<Value, ResendError> {
        self.create(emails, options).await
    }

    /// Sends a batch as PHP's `Resend\Service\Batch::create()` does.
    pub async fn create(
        &self,
        emails: &[SendEmailRequest],
        options: &BatchOptions,
    ) -> Result<Value, ResendError> {
        self.0.batch_send(emails, options).await
    }
}

crud!(
    Domains,
    "Domain",
    "domains",
    CreateDomainRequest,
    UpdateDomainRequest
);
impl Domains<'_> {
    write!("Domain::verify()", verify(id) POST ["domains", (id, "domains"), "verify"]: impl Serialize);
}

impl DomainClaims<'_> {
    write!("Domains\\Claim::create()", create() POST ["domains", "claims"]: impl Serialize);
    read!("Domains\\Claim::get()", get(id) GET ["domains", (id, "domains"), "claims"]);
    action!("Domains\\Claim::verify()", verify(id) ["domains", (id, "domains"), "claims", "verify"]);
}

impl DomainForge<'_> {
    write!("Domains\\Forge::enable()", enable(id) POST ["domains", (id, "domain"), "forge"]: impl Serialize);
}

impl ApiKeys<'_> {
    /// Calls PHP's `ApiKey::create()` equivalent and wraps the issued token.
    pub async fn create(&self, request: &CreateApiKeyRequest) -> Result<SensitiveResponse, ResendError> {
        self.0.issue_credential("api-keys", request).await
    }

    list!("ApiKey::list()", list()["api-keys"]);
    write!("ApiKey::update()", update(id) PATCH ["api-keys", (id, "api-keys")]: UpdateApiKeyRequest);
    read!("ApiKey::remove()", remove(id) DELETE ["api-keys", (id, "api-keys")]);
}

impl Audiences<'_> {
    write!("Audience::create()", create() POST ["audiences"]: CreateAudienceRequest);
    read!("Audience::get()", get(id) GET ["audiences", (id, "audiences")]);
    list!("Audience::list()", list()["audiences"]);
    read!("Audience::remove()", remove(id) DELETE ["audiences", (id, "audiences")]);
}

impl Contacts<'_> {
    write!("Contact::create()", create() POST ["contacts"]: CreateContactRequest);
    read!("Contact::get()", get(id) GET ["contacts", (id, "contacts")]);
    write!("Contact::update()", update(id) PATCH ["contacts", (id, "contacts")]: UpdateContactRequest);
    read!("Contact::remove()", remove(id) DELETE ["contacts", (id, "contacts")]);

    /// Lists contacts as PHP's `Resend\Service\Contact::list()` does, including segment routing.
    pub async fn list(&self, options: &ListOptions) -> Result<Value, ResendError> {
        if let Some(id) = options.segment()? {
            return self
                .0
                .list(path!("segments", (id, "segments"), "contacts"), options, &[])
                .await;
        }
        self.0.list("contacts", options, &[]).await
    }
}

impl ContactImports<'_> {
    /// Uploads a CSV as PHP's `Resend\Service\Contacts\Import::create()` does.
    pub async fn create(&self, request: &ContactImportRequest) -> Result<Value, ResendError> {
        self.0.upload("contacts/imports", request.form()?).await
    }

    read!("Contacts\\Import::get()", get(id) GET ["contacts", "imports", (id, "contacts/imports")]);
    list!("Contacts\\Import::list()", list() ["contacts", "imports"]);
}

impl ContactSegments<'_> {
    action!("Contacts\\Segment::add()", add(contact, segment) ["contacts", (contact, "contacts"), "segments", (segment, "segments")]);
    list!("Contacts\\Segment::list()", list(contact) ["contacts", (contact, "contacts"), "segments"]);
    read!("Contacts\\Segment::remove()", remove(contact, segment) DELETE ["contacts", (contact, "contacts"), "segments", (segment, "segments")]);
}

impl ContactTopics<'_> {
    list!("Contacts\\Topic::list()", list(contact) ["contacts", (contact, "contacts"), "topics"]);
    read!("Contacts\\Topic::get()", get(contact) GET ["contacts", (contact, "contacts"), "topics"]);
    write!("Contacts\\Topic::update()", update(contact) PATCH ["contacts", (contact, "contacts"), "topics"]: impl Serialize);
}

crud!(
    ContactProperties,
    "ContactProperty",
    "contact-properties",
    impl Serialize,
    impl Serialize
);
crud!(
    Segments,
    "Segment",
    "segments",
    CreateSegmentRequest,
    UpdateSegmentRequest
);

impl Topics<'_> {
    write!("Topic::create()", create() POST ["topics"]: CreateTopicRequest, options);
    read!("Topic::get()", get(id) GET ["topics", (id, "topics")]);
    list!("Topic::list()", list()["topics"]);
    write!("Topic::update()", update(id) PATCH ["topics", (id, "topics")]: UpdateTopicRequest);
    read!("Topic::remove()", remove(id) DELETE ["topics", (id, "topics")]);
}

crud!(
    Broadcasts,
    "Broadcast",
    "broadcasts",
    CreateBroadcastRequest,
    UpdateBroadcastRequest
);
impl Broadcasts<'_> {
    list!("Broadcast::recipients()", recipients(id) ["broadcasts", (id, "broadcasts"), "recipients"], "type", "email", "bounce_type");
    write!("Broadcast::send()", send(id) POST ["broadcasts", (id, "broadcasts"), "send"]: SendBroadcastRequest);
    action!("Broadcast::cancel()", cancel(id) ["broadcasts", (id, "broadcasts"), "cancel"]);
    action!("Broadcast::duplicate()", duplicate(id) ["broadcasts", (id, "broadcasts"), "duplicate"]);
}

impl ClickedLinks<'_> {
    list!("Broadcasts\\ClickedLink::list()", list(id) ["broadcasts", (id, "broadcasts"), "clicked-links"]);
}

impl Templates<'_> {
    write!("Template::create()", create() POST ["templates"]: impl Serialize, options);
    read!("Template::get()", get(id) GET ["templates", (id, "templates")]);
    list!("Template::list()", list()["templates"]);
    write!("Template::update()", update(id) PATCH ["templates", (id, "templates")]: impl Serialize);
    read!("Template::remove()", remove(id) DELETE ["templates", (id, "templates")]);
    action!("Template::publish()", publish(id) ["templates", (id, "templates"), "publish"]);
    action!("Template::duplicate()", duplicate(id) ["templates", (id, "templates"), "duplicate"]);
}

impl Webhooks<'_> {
    /// Calls PHP's `Webhook::create()` equivalent and wraps the issued signing secret.
    pub async fn create(&self, request: &CreateWebhookRequest) -> Result<SensitiveResponse, ResendError> {
        self.0.issue_credential("webhooks", request).await
    }

    /// Calls PHP's `Webhook::get()` equivalent and wraps the active signing secret.
    pub async fn get(&self, id: &str) -> Result<SensitiveResponse, ResendError> {
        self.0.read_sensitive(path!("webhooks", (id, "webhooks"))).await
    }
    list!("Webhook::list()", list()["webhooks"]);
    write!("Webhook::update()", update(id) PATCH ["webhooks", (id, "webhooks")]: UpdateWebhookRequest);
    read!("Webhook::remove()", remove(id) DELETE ["webhooks", (id, "webhooks")]);

    /// Calls PHP's `Webhook::rotateSigningSecret()` equivalent and wraps the new signing secret.
    pub async fn rotate_signing_secret(&self, id: &str) -> Result<SensitiveResponse, ResendError> {
        self.0
            .issue_credential(
                path!("webhooks", (id, "webhooks"), "signing-secret", "rotate"),
                &serde_json::json!({}),
            )
            .await
    }

    /// Verifies webhook bytes as PHP's `Resend\Service\Webhook::verify()` does.
    pub fn verify(
        &self,
        payload: &[u8],
        headers: &WebhookHeaders,
        secret: &str,
        tolerance_secs: u64,
    ) -> Result<(), ResendError> {
        Ok(WebhookSignature::verify(
            payload,
            headers,
            secret,
            tolerance_secs,
        )?)
    }

    /// Verifies a PHP `Webhook::verify()` request against the supplied Unix clock.
    pub fn verify_at(
        &self,
        payload: &[u8],
        headers: &WebhookHeaders,
        secret: &str,
        tolerance_secs: u64,
        now_unix: i64,
    ) -> Result<(), ResendError> {
        Ok(WebhookSignature::verify_at(
            payload,
            headers,
            secret,
            tolerance_secs,
            now_unix,
        )?)
    }
}

impl WebhookEvents<'_> {
    list!("Webhooks\\Event::list()", list(webhook) ["webhooks", (webhook, "webhooks"), "events"]);
    read!("Webhooks\\Event::get()", get(webhook, event) GET ["webhooks", (webhook, "webhooks"), "events", (event, "events")]);
    action!("Webhooks\\Event::replay()", replay(webhook, event) ["webhooks", (webhook, "webhooks"), "events", (event, "events"), "replay"]);
}

impl WebhookEventAttempts<'_> {
    list!("Webhooks\\EventAttempt::list()", list(webhook, event) ["webhooks", (webhook, "webhooks"), "events", (event, "events"), "attempts"]);
}

crud!(
    Automations,
    "Automation",
    "automations",
    impl Serialize,
    impl Serialize
);
impl Automations<'_> {
    action!("Automation::duplicate()", duplicate(id) ["automations", (id, "automations"), "duplicate"]);
    action!("Automation::stop()", stop(id) ["automations", (id, "automations"), "stop"]);
}

impl AutomationRuns<'_> {
    list!("Automations\\Run::list()", list(id) ["automations", (id, "automations"), "runs"]);
    read!("Automations\\Run::get()", get(id, run) GET ["automations", (id, "automations"), "runs", (run, "runs")]);
}

crud!(Events, "Event", "events", impl Serialize, impl Serialize);
impl Events<'_> {
    write!("Event::send()", send() POST ["events", "send"]: impl Serialize, options);
}

impl Inboxes<'_> {
    write!("Inbox::create()", create() POST ["inboxes"]: impl Serialize);
    read!("Inbox::get()", get(inbox) GET ["inboxes", (inbox: inbox)]);
    list!("Inbox::list()", list()["inboxes"]);
    write!("Inbox::update()", update(inbox) PATCH ["inboxes", (inbox: inbox)]: impl Serialize);
    read!("Inbox::remove()", remove(inbox) DELETE ["inboxes", (inbox: inbox)]);
}

impl InboxAgent<'_> {
    read!("Inboxes\\Agent::get()", get(inbox) GET ["inboxes", (inbox: inbox), "agent"]);
    write!("Inboxes\\Agent::update()", update(inbox) PATCH ["inboxes", (inbox: inbox), "agent"]: impl Serialize);
}

impl InboxDrafts<'_> {
    list!("Inboxes\\Draft::list()", list(inbox) ["inboxes", (inbox: inbox), "drafts"]);
    write!("Inboxes\\Draft::create()", create(inbox) POST ["inboxes", (inbox: inbox), "drafts"]: impl Serialize, options);
    read!("Inboxes\\Draft::get()", get(inbox, id) GET ["inboxes", (inbox: inbox), "drafts", (id, "drafts")]);
    write!("Inboxes\\Draft::update()", update(inbox, id) PATCH ["inboxes", (inbox: inbox), "drafts", (id, "drafts")]: impl Serialize);
    read!("Inboxes\\Draft::remove()", remove(inbox, id) DELETE ["inboxes", (inbox: inbox), "drafts", (id, "drafts")]);
    write!("Inboxes\\Draft::send()", send(inbox, id) POST ["inboxes", (inbox: inbox), "drafts", (id, "drafts"), "send"]: impl Serialize, options);
}

impl InboxLabels<'_> {
    read!("Inboxes\\Label::list()", list(inbox) GET ["inboxes", (inbox: inbox), "labels"]);
    write!("Inboxes\\Label::create()", create(inbox) POST ["inboxes", (inbox: inbox), "labels"]: impl Serialize);
    write!("Inboxes\\Label::update()", update(inbox, id) PATCH ["inboxes", (inbox: inbox), "labels", (id, "labels")]: impl Serialize);
    read!("Inboxes\\Label::remove()", remove(inbox, id) DELETE ["inboxes", (inbox: inbox), "labels", (id, "labels")]);
}

impl InboxThreads<'_> {
    list!("Inboxes\\Thread::list()", list(inbox) ["inboxes", (inbox: inbox), "threads"], "folders", "labels", "read");
    list!("Inboxes\\Thread::search()", search(inbox) ["inboxes", (inbox: inbox), "threads", "search"],
        "query", "from", "to", "cc", "bcc", "has_attachment", "start_date", "end_date", "folders", "labels", "read");
    read!("Inboxes\\Thread::get()", get(inbox, thread) GET ["inboxes", (inbox: inbox), "threads", (thread, "threads")]);
    write!("Inboxes\\Thread::update()", update(inbox, thread) PATCH ["inboxes", (inbox: inbox), "threads", (thread, "threads")]: impl Serialize);
    read!("Inboxes\\Thread::remove()", remove(inbox, thread) DELETE ["inboxes", (inbox: inbox), "threads", (thread, "threads")]);
}

impl ThreadEmails<'_> {
    list!("Inboxes\\Threads\\Email::list()", list(inbox, thread) ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "emails"]);
    read!("Inboxes\\Threads\\Email::get()", get(inbox, thread, email) GET ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "emails", (email, "emails")]);
    write!("Inboxes\\Threads\\Email::reply()", reply(inbox, thread, email) POST ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "emails", (email, "emails"), "reply"]: impl Serialize, options);
    write!("Inboxes\\Threads\\Email::forward()", forward(inbox, thread, email) POST ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "emails", (email, "emails"), "forward"]: impl Serialize, options);
}

impl ThreadLabels<'_> {
    write!("Inboxes\\Threads\\Label::add()", add(inbox, thread) POST ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "labels"]: impl Serialize);
    write!("Inboxes\\Threads\\Label::set()", set(inbox, thread) PUT ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "labels"]: impl Serialize);
    read!("Inboxes\\Threads\\Label::remove()", remove(inbox, thread, label) DELETE ["inboxes", (inbox: inbox), "threads", (thread, "threads"), "labels", (label, "labels")]);
}

impl Logs<'_> {
    read!("Log::get()", get(id) GET ["logs", (id, "logs")]);
    list!("Log::list()", list()["logs"]);
}

impl Suppressions<'_> {
    read!("Suppression::get()", get(id) GET ["suppressions", (id, "suppressions")]);
    write!("Suppression::add()", add() POST ["suppressions"]: impl Serialize);
    list!("Suppression::list()", list()["suppressions"]);
    read!("Suppression::remove()", remove(id) DELETE ["suppressions", (id, "suppressions")]);
}

impl SuppressionBatch<'_> {
    write!("Suppressions\\Batch::add()", add() POST ["suppressions", "batch", "add"]: impl Serialize);
    write!("Suppressions\\Batch::remove()", remove() POST ["suppressions", "batch", "remove"]: impl Serialize);
}

impl Usage<'_> {
    read!("Usage::get()", get() GET ["usage"]);
}
