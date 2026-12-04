# 飞记 Web MVP

这份实现让桌面 Chrome 运行飞记 Mac 的 GPUI 工作区。从首页、侧栏或搜索打开文档，继续使用 Mac 的编辑器和工具栏。可打开 [工作区演示](https://feinotes-web-mvp.vercel.app/workspace/?demo=1) 在合成文档库里试用。浏览器沿用飞记的 v4 CloudKit 私有同步区和 Loro 变更格式。此前的 CloudKit 测试入口为 [飞记 · Web MVP](https://feinotes-web-mvp.vercel.app/mvp/)。

## 构建和本地预览

浏览器工作区共用 Quiet.md 的 GPUI Web 入口、Inter 与 JetBrains Mono 字体和 Canvas 中文回退。飞记的浏览器文档库由 `browser_sync` 接到该入口。以下命令从仓库根目录运行。

```sh
rustup target add wasm32-unknown-unknown --toolchain 1.99.1
rustup run 1.99.1 cargo install wasm-bindgen-cli --version 0.2.129 --locked --root packaging/web/.tools
WASM_BINDGEN="$PWD/packaging/web/.tools/bin/wasm-bindgen" packaging/web/scripts/build.sh
python3 packaging/web/serve.py
```

Web 构建默认使用偏向体积的 `web` profile。需要和通用发布构建对照时，可设置 `FEINOTES_WEB_PROFILE=release`。

打开 [本地演示](http://127.0.0.1:4173/?demo=1) 即可使用独立的合成文档库，无需登录。演示编辑保存在当前浏览器。访问 [/qa.html](http://127.0.0.1:4173/qa.html) 可运行 100 份文档恢复、10 轮并发编辑、文件夹层级转换和 IndexedDB 事务中止恢复等合成用例。JavaScript 测试用 `node --test packaging/web/tests/*.test.mjs` 运行。

## Pages 只读工作区

`website/w/` 保存生产宿主，包含 CloudKit 只读权限、`/w/` 的存储作用域和 Service Worker。完成 WASM 构建后，使用以下命令把该宿主与新编辑器打包到仓库外部的新目录。

```sh
python3 packaging/web/scripts/stage-pages.py /path/to/new-web-candidate
```

Pages 打包需要 Brotli CLI。输出的 `w/` 包含离线清单、Brotli 编辑器和 gzip 回退版本。
静态服务器按原始文件提供 `.br` 和 `.gz`，由客户端解码。生产 CloudKit 配置由官网部署时注入。

## Static website candidate

After building the WASM bundle, stage the website and the application together:

```sh
python3 packaging/web/scripts/prepare-static.py --website /path/to/new/staging-directory
python3 -m http.server --bind 127.0.0.1 --directory /path/to/new/staging-directory 4174
```

The website's Web App link opens `/web/`. A new browser library opens locally. Select iCloud in Settings to connect. The account has its own library and the browser remembers the active library.

Keep `/share/` associated with the native app. When the invitation reaches the browser, Continue in Browser carries it to `/web/` via the URL fragment. The workspace keeps the invitation through Apple sign-in, reopens an existing membership directly, and offers the native app for first-time acceptance in the current public candidate. The fragment is removed when the invitation closes. The browser bundle contains no diagnostic pages. For the Apple SDK compatibility tests, set `FEINOTES_CLOUDKIT_SDK_FIXTURE` to the path of the locally saved SDK fixture when it is kept outside `packaging/web/reference/`.

For a local CloudLab test, pass the Development browser configuration as the optional positional argument to the staging command. Its Apple post-message origin must match the HTTPS test origin. Use a separate staging directory for each environment and keep Development configuration out of the public website artifact.

Add `--cloud-read-only` to the `--website` staging command for the read-only
iCloud preview. The browser validates the private library owner before opening the
workspace and saves the session for the same browser profile and origin. It
keeps the session out of cookies and clears it across tabs on sign-out. The local
library remains editable. To stage live reading, use a Development browser
configuration approved for the exact preview origin.

## 连接现有 Mac 测试资料库

测试站使用 `config.example.json` 对应的容器和隔离测试区。配置中的浏览器 API 令牌须允许测试站的确切 HTTPS 来源，回调模式使用 Post Message。网页接收来自本次独立 Apple 窗口的消息，以私有区增量拉取作为第一个授权请求，再根据私有区所有者选择 IndexedDB 资料库。网页把会话保留在内存，刷新后可继续编辑缓存，需要重新授权才能恢复云同步。

离线保存使用一次 IndexedDB 事务写入文档快照、待传变更和拉取游标。同步由 Chrome 直接请求 CloudKit。无法安全编辑的数据类型按只读展示，用户可从工具栏导出当前文档的恢复副本。

为测试站打包时使用 `python3 packaging/web/scripts/prepare-static.py <Development 配置文件>`，并保留 gzip WASM 的 `Content-Encoding` 和 `Content-Type`。Service Worker 和 IndexedDB 均以应用路径为作用域。中国大陆账号的附件上传仍需验证 Apple 上传端点的 CORS 支持。遇到上传失败时，待传变更继续保存在浏览器。
