# Resend core threat model

The client sends a bearer credential and message data to the configured Resend
endpoint. It also parses remote API responses and verifies webhook requests
before the application processes their payloads.

| Boundary | Risk | Control |
| --- | --- | --- |
| API endpoint | Redirects or injected credentials route the bearer key to a different host | The client rejects embedded URL credentials and disables redirects. The default endpoint uses TLS. |
| Client diagnostics | Logs or error displays disclose the bearer key or a signing secret | Secret wrappers redact both display formats. The Authorization header is sensitive. Error formatting omits response fields that can contain credentials. The client also scrubs echoed API keys from error details. |
| Resource paths | Identifiers alter the endpoint, query, or resource addressed | Each identifier is validated and encoded as one path segment. |
| Message data | Newlines or controls inject header fields | Header names use HTTP token syntax. Header values and address inputs reject control characters. Custom header values permit horizontal tabs. |
| Attachments | Invalid base64 or excessive decoded data reaches the API | The client enforces a per-message budget before sending. Remote attachments use credential-free HTTPS URLs. |
| Webhook requests | Payload tampering, duplicate headers, replay, or signature timing exposes a verifier weakness | The verifier authenticates the original bytes with HMAC-SHA256. It rejects duplicate Svix headers, checks the timestamp against an inclusive tolerance, and compares every version-one signature without an early match exit. |

Treat the base URL as trusted configuration. Explicit HTTP endpoints send the
bearer credential over plaintext. Remote attachment bytes are fetched by Resend
and do not count toward the client's inline byte budget.

Timestamp tolerance limits replay age. Applications that need once-only
processing must deduplicate webhook message IDs during that window. Verify
against the original request body before JSON parsing.
