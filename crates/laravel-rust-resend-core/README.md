# laravel-rust-resend-core

Rust port of [`resend/resend-php`](https://github.com/resend/resend-php) v1.20.0.
Use it to call the Resend API from an async Rust application and verify Svix
webhooks without a Laravel dependency.

Set `RESEND_API_KEY` and construct the client with `ResendClient::from_env()`.
Set `RESEND_BASE_URL` to override the endpoint. Use `SendEmailRequest::new()`
to build an email and call `client.emails().send()` to send it. Responses are
JSON values and retain fields added by Resend.

Pass the original HTTP body and the three `svix-*` headers to
`WebhookSignature::verify()`. Verify the signature before parsing the body.

Requires Rust 1.99. MIT licensed. Community package, not affiliated with Laravel.
