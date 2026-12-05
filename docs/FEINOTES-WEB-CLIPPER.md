# Fei Notes Clipper

A Chromium Manifest V3 preview for Chrome and Edge on macOS. It saves an article, a selection, a picked area, a link, or explicitly pasted content as an editable Fei Notes document. See the [Chinese user guide](../extensions/fei-notes-clipper/README.md) for the interaction details.

## Install a local preview

Install the pinned Rust toolchain, Xcode, and Python 3.9 or later. From the repository root, build the isolated app:

```sh
python3 -B extensions/fei-notes-clipper/host/build-preview.py
```

Open the generated Fei Notes Clipper Preview.app and go to Settings → Web Clipper → Install Web Clipper. The in-app setup guide stays visible as you switch to Chrome. Use Open Chrome and Copy extensions address, paste the address into Chrome’s address bar, turn on Developer mode, and confirm the step in the guide. macOS sandbox rules prevent an app from delivering `chrome://extensions/` directly to Chrome because Chrome does not declare that URL scheme; the guide does not request Automation permission. Drag the folder from Fei Notes onto Chrome’s Extensions page, or use Load unpacked with the copied path. Confirm when the extension appears in Chrome, then open the Fei Notes website from the guide and try saving it with Fei Notes Clipper → Article. The clipper popup links to the browser’s shortcut settings and also offers the Fei Notes website when the active tab cannot be clipped.

The preview and macOS release builder both stage the runtime files under `Contents/Resources/FeiNotesClipper` before signing. The preview reads its version from the extension manifest. Release packaging uses the Mac release version for the bundled extension. Both pin the public manifest key and use the bundled extension's messaging host. Reload the Chrome extension when updating the app in place. Reconnect and load it from the new path if the app moves.

The guide registers the native host in Chrome’s existing data directory. Sandboxed builds ask the user to select Chrome’s real data folder with the system picker; a writable `Google/Chrome` directory inside the app container is not a Chrome profile and must never count as a successful installation. The folder picker opens at the default Chrome data directory. Choosing an unrelated folder keeps the guide at this step and lets you choose again. If Chrome uses a custom data directory, open that Chrome instance before choosing its data directory. If Chrome is absent, the same window offers the Chrome download and lets the user check again.

For iterative extension development, load the source directory and run `zsh extensions/fei-notes-clipper/host/install.sh --preview <preview-directory> --id <extension-id>`. The source extension keeps its development host and can be tested in Edge with `--browser edge` and `edge://extensions`.

## Architecture and privacy

The Chromium popup, context menu and shortcuts go through the same service worker. Full-page, selection and element-picker capture use the current page's already-rendered DOM. The worker sends the mode, title, source URL and HTML to the native host. The packaged host runs as a command of the native app executable, stages a local payload, and opens that app with `feinotes://clip/<uuid>`. Chrome setup and clip delivery use `NSWorkspace` in the signed process rather than a sandboxed `/usr/bin/open` subprocess, and wait for its launch completion. The app imports into the personal library and acknowledges the persisted result. The worker shows success upon that acknowledgement; writing a host manifest or accepting a launch request alone does not verify clipping.

The user's clip destination and default inbox live in local library settings as folder IDs. The inbox is an ordinary folder created when needed. Folder metadata carries the clipper icon marker through normal library sync. The active destination uses the standard folder outline with a scissors mark and inherits the regular folder color and selection styling.

`crates/core/src/web_clip.rs` resolves and filters URLs on the parsed HTML tree and reuses the HTML paste pipeline in `crates/core/src/paste.rs`. It adds a neutral callout with the clickable source and the local capture date. It also reports whether the HTML yielded editable content. Browser page HTML cannot attach local files through image URLs. Remote images retain their source URLs.

The extractor picks a readable root and traverses the corresponding scroll surfaces. It merges virtualized content by visible text, media and scroll position, and restores expanded sections and the scroll position. The picker shares this pipeline for parent elements and for a block range with two spatial endpoints. Native lists, ARIA levels and CSS list items produce editable list blocks. Rendered foreground and inline background colors survive capture. Narrow adapters recover semantics for nonstandard editor blocks and document bylines. Site identity and application block IDs play no part in extraction.

HTML paste and browser clips give unsized table columns the same content-based sizing used for Markdown tables. A merged cell contributes to the width of its span. Explicit column widths and widths already saved in a document are preserved.

Full-page clipping includes a photo carousel inside the article or a carousel or video player beside its matching page heading. Swiper and ARIA carousel markup identify slides. The extractor preserves slide order, removes loop duplicates and resolves lazy images from their DOM sources. Selected text in an already-open dialog can be saved separately.

For discussion pages, a matching primary heading and a separate, vertically aligned reply panel can positively identify the lead post. Full-page capture keeps the post body. Replies remain available to selection and element capture. The fixture uses unsemantic markup to exercise structural detection without site-specific selectors.

Capture starts after an explicit action. The extension works with the rendered content in the current tab. Copy-event handlers, a nonselectable surface, and the site name do not trigger link fallback. Fallback is reserved for missing usable content or unavailable browser injection. The selection tool uses two endpoints when there is no usable DOM selection. The Paste action saves content explicitly pasted into the popup. It works on browser-internal tabs and does not attach the active tab as the source.

There is no clip upload or analytics service. The host stages the request with owner-only permissions and removes its temporary files after the attempt. If an import is saved in a synced library, Fei Notes applies that library's regular sync settings. The preview uses its own local SQLite library.

## Article presentation and images

Article clips keep the full source link behind a compact domain label. Long social preview titles use a short title when the page supplies no matching heading. Browser capture preserves computed text emphasis and alignment, the displayed size of small images, and simple figure captions as editable native image captions. Captions with links remain separate so those links stay editable.

The extension saves decoded images from the current tab as local assets, including images backed by browser-only blob URLs. When the image is not readable directly, the browser tries its ordinary anonymous CORS path. The extension can also crop the relevant image rectangles from the active top-level tab as it scrolls. The tab capture stays in memory, and only crops of fully visible, uncovered images in the clip are sent to Fei Notes. This uses the existing `activeTab` grant. Pixel copies use WebP and are limited to 1,600 pixels on the longest side. Animated images captured as pixels become still frames. The same image pipeline saves large rendered canvas graphics and meaningful inline SVG figures as static images. Their figure captions remain editable.

If a crop or asset exceeds the size budget or cannot be captured, a usable HTTP(S) image address is kept and the clip reports that some images were not saved locally. Opening such an image may contact its origin. Cross-origin images that never fit inside the available viewport, browser frames without access to the top-level tab, and covered or clipped images can fall into this path.

## Video references

`media.js` reads native video sources, player URLs from iframe attributes, and a few documented player widgets. A host-and-path registry identifies known player endpoints. The same editable callout shows the resulting link for every provider. Known player URLs are converted to watch URLs where the embed needs an embedding site or a canonical watch address is available. Other usable URLs are kept with their playback parameters. A native player without an HTTP(S) source links to the source page. Generic iframe references require an explicit `VideoObject` annotation or a direct media URL. A video link opens in the browser. Capture uses the surrounding page's DOM attributes and does not download streams or run the embedded player in a Fei Notes document.

Small decorative inline images with adjacent text are omitted during capture. Inline size and the decoration semantics both matter. An image chosen on its own remains an image.

## Brand assets

Use [the Fei Notes app artwork](../packaging/macos/fei-notes.png) for Fei Notes previews. The `site/` directory belongs to upstream Quiet.md and contains its own artwork. The app preview and release both generate the native bundle icon from the Fei Notes PNG and declare it in `Info.plist`. Chrome's icon sizes are generated from the same PNG with metadata removed. To regenerate and verify them, install Pillow and run:

```sh
python3 tools/branding/fei_clipper_icons.py
python3 tools/branding/fei_clipper_icons.py --check
```

The popup and picker use the Fei Notes interface accent, popover surfaces, and spacing from the [design system](design/DESIGN_SYSTEM.md). The current recommendation uses a subtle tint and leaves keyboard focus with the user. Both surfaces follow the system's light or dark appearance.

## Verification

```sh
for script in extensions/fei-notes-clipper/*.js; do node --check "$script" || exit; done
node extensions/fei-notes-clipper/tests/test_media.js
python3 -B extensions/fei-notes-clipper/tests/test_package.py
python3 -B extensions/fei-notes-clipper/tests/test_host.py
cargo test --locked -p fdl_core --lib web_clip
cargo test --locked -p fdl_core --lib paste
cargo test --locked --bin quiet_md --features cloudkit-sync web_clip
cargo test --locked --bin quiet_md --features cloudkit-sync clipper_host
python3 -m http.server 8765 --bind 127.0.0.1 --directory extensions/fei-notes-clipper
```

Check the popup in both appearances, the article and range modes, the element picker, the link-only result, and Paste with plain text and rich text. The fixtures cover [article formatting](http://127.0.0.1:8765/tests/article.html), [virtualized scrolling](http://127.0.0.1:8765/tests/virtual.html), the [custom editor DOM](http://127.0.0.1:8765/tests/editor.html), and [video references](http://127.0.0.1:8765/tests/media.html). Open the [browser capture checks](http://127.0.0.1:8765/tests/test_capture.html) for the discussion and ordinary article regressions. Clip the [cross-origin image fixture](http://127.0.0.1:8765/tests/image-crops.html) with the installed extension, then verify both image blocks reopen from local assets, including the first image's caption.

Keep browser profiles, captured pages, inbox contents, database files, and raw screenshots or logs out of Git and PRs. Use synthetic fixtures and screenshots for public reports. Local QA artifacts can stay in the ignored `clipper-e2e-evidence/` directory.

See [Chrome native messaging](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging/) for the host protocol and registration locations.
