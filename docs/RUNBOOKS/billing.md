# Billing and plan entitlements

Use this procedure for `songbird-billing` incidents. Check the provider event,
the purchase record and the token redemption separately. The [plans and entitlement
protocol](../PROTOCOL.md#14-plans-entitlements-and-abuse) describes the boundaries
between these operations.

## What it does

Billing verifies purchases with the App Store, Google Play and Mollie, keeps each
subscription's state in **its own database** under keyed hashes of the providers' identifiers,
and issues anonymous plan tokens against it. Accounts redeem the tokens at `api`. Billing never
sees an account and has no access to the registry. Its secrets (the providers' keys, the token
secret, its database credential) are mounted into the billing container only, which runs as a
uid of its own (`billing_uid`).

## Health

- `/readyz` on its admin port (9106) goes ready once the database is reachable and the
  listener bound.
- Apps that cannot fetch tokens keep the plan they have until its month and 3 days of grace
  are over: an outage of billing degrades nothing for up to a few days. Redemption is `api`'s
  and needs only the token secret.

## Failures

| Symptom | Likely cause | Action |
| --- | --- | --- |
| Token requests answer 503 `provider` | Apple, Google or Mollie unreachable | Check the provider's status page. Nothing to do: apps retry, plans in force keep working until their month's end and grace |
| The app says the server "doesn't take App Store payments yet" (404 `apple`) | No `[billing.apple]` in billing's configuration | Configure it (the test server's `setup.sh` does); the app keeps the purchase unfinished and hands it over again at its next start |
| Every Apple request is 403 `proof` | The pinned root, the bundle ID or the environment in `[billing.apple]` | Check `root_ca` (Apple Root CA - G3; billing refuses to start in production with another), `bundle_id`, `environment` |
| Apple notifications answer 400 | Sandbox notifications sent to production (or the reverse), or another app's | Check the URLs registered in App Store Connect for each environment |
| Google notifications answer 401 | The Pub/Sub push subscription's audience or service account differs from `push_audience` / `push_email` | Fix the subscription or the configuration; Pub/Sub retries |
| Mollie webhooks answer 503 | The database or Mollie | Mollie retries for hours; check the database |
| Many 429 `cap` | A subscription asking for more tokens than its plan's month allows (2 Plus, 7 Family) | Expected for a reinstalled app that already spent its spare. Support can grant a month (`songbird-admin plans grant`) |

## Free Plus while testing

A deployment whose testers can't buy turns on the testing floor: every account holds Plus through
a last day. `songbird-admin plans testing on --days N | off | show` (with `--confirm` and the
audit log, as grants); on the test server, `deploy/dev-vps/deploy.sh … testing-on | testing-off |
testing`. Services pick it up at their next poll. Turning it off deletes nothing: accounts over
Free's limits keep what they have and can't add more. `GET /v1/entitlements` carries
`testing_until` while it holds. Never leave it on in production by accident: `testing` (`show`)
says whether it is.

## Rotating the token keys

Add a key ID to `[billing.tokens] keys` and `[api.tokens] keys` (the highest issues), ship an
app build that pins the new public key (`GET /v1/tokens/keys`), wait two months (a token is
redeemable for its month and the one before), then drop the old ID from both.

## Owner's set-up (once)

- App Store Connect: the products (Plus and Family, monthly and yearly, one subscription
  group), an In-App Purchase key for the App Store Server API, and the Server Notifications V2
  URL `https://<billing>/v1/billing/apple` for production and for the sandbox.
- Play Console: the subscriptions, a service account with the Play Developer API, a Pub/Sub
  topic for real-time developer notifications with a **push** subscription to
  `https://<billing>/v1/billing/google`, authenticated with a service account (its e-mail is
  `push_email`, the audience `push_audience`).
- Mollie: a test-mode API key for the sandbox, then a live key; the webhook URL is per request.
- Counsel: VAT records for direct sales (Mollie): Songbird is the merchant of record.

## Buying in TestFlight against the test server

TestFlight builds buy in Apple's sandbox: each tester uses their own Apple Account, nothing is
charged, and TestFlight renews a subscription about once a day, up to six times, whatever its
period. There is no mock anywhere: the app asks the real App Store, billing checks Apple's
real signature. What has to exist, in order in App Store Connect:

1. **Agreements, Tax, and Banking → Paid Apps**: accepted by the Account Holder, with a bank
   account and the tax forms, until its status is **Active**. Until then StoreKit returns no
   products, even in the sandbox, and the app says the test build "found no plans in App Store
   Connect".
2. **Apps → Songbird (`chat.songbird.app`) → Monetization → Subscriptions**: one subscription
   group (reference name "Songbird", with a display name in at least one localization), and
   in it four auto-renewable subscriptions whose **Product IDs are exactly** `plus.monthly`,
   `plus.yearly`, `family.monthly`, `family.yearly` (1 month, 1 year, 1 month, 1 year). Levels:
   Family above Plus, so moving between them is an upgrade or downgrade, never two
   subscriptions at once. Family Sharing **off** (Songbird's Family is its own seats).
3. For each subscription: **Availability** (the countries the testers are in), a **price**
   (the Mollie prices for comparison: Plus €2.99 / €29.99, Family €4.99 / €49.99), a
   **localization** (display name and description), and the **Review Information** (a
   screenshot of the Subscription page and a note). Each must reach **Ready to Submit**;
   "Missing Metadata" products are not returned to the app.
4. **App Information → App Store Server Notifications → Sandbox Server URL**:
   `https://billing.songbird.chat/v1/billing/apple`, **Version 2**. (The production URL waits
   for the production server.)
5. Optional, recommended: **Users and Access → Integrations → In-App Purchase**: generate a key,
   note the Issuer ID and Key ID, download the `.p8` (once), keep it outside the repository,
   and deploy with `SONGBIRD_APPLE_IAP_KEY=… SONGBIRD_APPLE_IAP_KEY_ID=… SONGBIRD_APPLE_IAP_ISSUER_ID=…
   deploy/dev-vps/deploy.sh …`. Without it billing trusts each signed transaction until its
   expiry and learns of renewals and refunds from the notifications alone.
6. Redeploy the test server (`deploy/dev-vps/deploy.sh <ssh-target> songbird.chat <ip>`):
   billing then runs with `[billing.apple]` (bundle `chat.songbird.app`, Apple's root) and
   the four products.

No new app build is needed: the products load at run time. Check: You → Subscription shows the
App Store's prices and "This is a test build: purchases go through Apple's sandbox and cost
nothing"; Get Plus opens Apple's sheet marked [Environment: Sandbox]; afterwards the page says
"You're on Plus". Sandbox accounts (Users and Access → Sandbox) are needed only for builds run
from Xcode, not for TestFlight.

## Webhook floods

Mollie's webhook carries only a payment ID, which billing fetches back from Mollie: made-up IDs
cost one Mollie API call each. Billing does not budget the path (a budget per range could refuse
Mollie's own calls). Rate-limit `POST /v1/billing/mollie/webhook` at the edge (Mollie's documented
retry pace is a few calls per payment); on a flood, lower that limit and watch
`billing` logs for "provider" errors. Each real payment still counts once, whatever is replayed.
