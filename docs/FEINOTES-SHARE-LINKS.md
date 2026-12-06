# Fei Notes invitation links

Copied invitations use `https://feinotes.app/s/?v=2&u=<encoded>`. The
payload is the full Apple HTTPS share address encoded as unpadded Base64URL.
This preserves the region, parameters and fragment in CloudKit's original
address. The static page relays the same envelope to the app. Raw Apple
invitation URLs can also be pasted into the app. Existing `/share/` invitations
keep working with both v2 and the older `?g=<id>` for global iCloud and
`?c=<id>` for iCloud China. The landing page carries the original payload to
the selected destination.

Both `src/sharing/links.rs` and `website/share/links.mjs` validate the envelope
and accept only supported iCloud HTTPS share addresses. The envelope grants
no access by itself. CloudKit verifies the Apple Account and sharing scope.

## Opening

The Mac and mobile apps receive `feinotes://share/?v=2&u=<encoded>` or the
corresponding legacy custom URL. Custom URLs and HTTPS Universal Links enter
the same bounded invitation queue,
reuse the current window and show a confirmation. Opening a link never accepts
an invitation automatically. Busy requests retain their queued URL.

The landing page offers an explicit choice between the existing
`feinotes://share/` app URL and the Web workspace. The Web workspace can return
the visitor to the same invitation in the app when Apple requires it.
An older installed app can use the same custom-scheme URL from the landing page.

No document content or remote destination is fetched by this page. It has no
analytics, advertising or external script. The encoded invitation in the requested URL
is visible to the hosting provider. Referrer and indexing restrictions are
specified in HTML rather than a hosting-specific headers configuration.

## GitHub Pages

`website/` is the source for the existing `.github/workflows/fei-website.yml`
publication workflow. `/s/` and `/share/` serve the same static page. Pages
dereferences the short entry's symlink when it builds the artifact. Neither
route needs dynamic rewrites. Preserve the custom domain, HTTPS, and the
existing email DNS records.

The association file keeps `/share/*` for invitations. An object link uses
`/o/?id=…`, with a candidate association restricted to the 44-character ID.
When a browser loads the page, it redirects to `/w/#object=…`. The browser
workspace and the short invitation landing page stay out of the association.
In browsers that show the Open in App banner, an open iCloud document or
folder hands the same object ID to the installed app using
`feinotes://o/?id=…`. The workspace address stays at `/w/`. On the home
page, the banner only launches the app. The app checks the current
iCloud account and access through the same object-link resolver.
Check the signed Mac and mobile entitlements and Apple's CDN. Before enabling
a new associated path, verify that an older signed app can handle the route or
that the affected builds are no longer supported.

## Verification

Run `node tools/test-share-links.mjs` for the two paths, payload fidelity, invalid URLs, the bilingual destination choice, and copy behavior. The
offline `tools/harness/sharing_ui.py` additionally verifies that personal sidebar
order and expanded children survive shared navigation, shared titles update
before saving, shared drag order persists without touching personal metadata, and
member / deletion recovery flows remain isolated. Pointer drags and deletion
with a collapsed folder at the top are included.

Check installed signed-app cold/warm start, no-window reopening, invalid links
and two-account CloudKit access separately from these synthetic regressions.
Record the exact website snapshot, Pages run, DNS and app artifact in the local
release evidence. Previous Vercel deployment evidence remains historical, not
proof that the GitHub Pages transition is complete.

Apple references: [Associated domains](https://developer.apple.com/documentation/xcode/supporting-associated-domains),
[Universal Link debugging](https://developer.apple.com/documentation/technotes/tn3155-debugging-universal-links).

## Creation and local updates — 2026-11-17

First successful invitation copies a localized message, document title and link.
Failed requests do not copy a success message. Scripted QA stores this text in
memory instead of writing the system clipboard. Management offers moving the
original into personal Trash through the existing confirmation; cancelling
leaves both documents intact. In-place conversion requires cross-library
identity/reference, attachment and pending-CRDT migration with failure rollback;
this pass retains the separate shared-copy mechanism.

Both contexts reuse the same section header. Local edits update title, icon,
modification time and ordering before saving. Opened/new shared documents publish
metadata directly to the shared list, including the first row without waiting
for polling. Open-document metadata is retained across background polls. Remote
discovery still uses bounded CloudKit polling; received changes update the UI.
The invitation page now uses the home page visual context and versioned scripts.

Shared sidebar rows use the same drag, spring, lift, landing and removal renderer
as My Documents. Their flat manual order is a separate local SQLite setting
(`shared-sidebar-order`), independent of document metadata and CloudKit content.
Successful invitation creation copies only a short invitation line and the link;
copy feedback uses the existing transient toast above the member sheet. Errors
remain in the sheet and all management controls remain in its scrollable body.
Automatic selection after deletion uses a remaining visible document, preserving
folder expansion; if none is visible, it returns Home.
