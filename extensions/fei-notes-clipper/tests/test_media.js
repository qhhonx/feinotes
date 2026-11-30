const assert = require("node:assert/strict");
globalThis.chrome = { i18n: { getMessage: () => "Video" } };
require("../media.js");
const { reference } = globalThis.FeiNotesClipMedia;
const base = "https://example.test/article";
const samples = [
  ["YouTube", "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ?start=35", "https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=35"],
  ["Vimeo", "https://player.vimeo.com/video/123456", "https://vimeo.com/123456"],
  ["Wistia", "https://fast.wistia.net/embed/iframe/abcd123456?web_component=true"],
  ["Dailymotion", "https://geo.dailymotion.com/player/example.html?video=xsample", "https://www.dailymotion.com/video/xsample"],
  ["Twitch", "https://player.twitch.tv/?video=v12345&parent=example.test", "https://www.twitch.tv/videos/12345"],
  ["Kick", "https://player.kick.com/example", "https://kick.com/example"],
  ["Rumble", "https://rumble.com/embed/v1234a/"],
  ["VK Video", "https://vkvideo.ru/video_ext.php?oid=-12&id=34"],
  ["Loom", "https://www.loom.com/embed/example123", "https://www.loom.com/share/example123"],
  ["Streamable", "https://streamable.com/e/abcd", "https://streamable.com/abcd"],
  ["TikTok", "https://www.tiktok.com/player/v1/123456789"],
  ["Instagram", "https://www.instagram.com/reel/AbcdE123/embed/"],
  ["Facebook", "https://www.facebook.com/plugins/video.php?href=https%3A%2F%2Fwww.facebook.com%2Fexample%2Fvideos%2F12345%2F", "https://www.facebook.com/example/videos/12345/"],
  ["X", "https://twitter.com/i/videos/tweet/123456789"],
  ["哔哩哔哩", "//player.bilibili.com/player.html?bvid=BV1Example12&p=2", "https://player.bilibili.com/player.html?bvid=BV1Example12&p=2"],
  ["AcFun", "https://www.acfun.cn/player?id=12345"],
  ["腾讯视频", "https://v.qq.com/txp/iframe/player.html?vid=abc123", "https://v.qq.com/x/page/abc123.html"],
  ["优酷", "https://player.youku.com/embed/XExample=="],
  ["爱奇艺", "https://www.iqiyi.com/v_abcd.html"],
  ["抖音", "https://open.douyin.com/player/video?vid=123456789", "https://www.douyin.com/video/123456789"],
  ["快手", "https://www.kuaishou.com/short-video/abc123"],
  ["西瓜视频", "https://www.ixigua.com/iframe/123456789", "https://www.ixigua.com/123456789"],
  ["芒果 TV", "https://www.mgtv.com/b/123/456.html"],
  ["TED", "https://embed.ted.com/talks/example_talk", "https://www.ted.com/talks/example_talk"],
  ["Cloudflare Stream", "https://customer-demo.cloudflarestream.com/abc123/iframe"],
  ["Mux", "https://player.mux.com/abc123"],
  ["Brightcove", "https://players.brightcove.net/123/example_default/index.html?videoId=456"],
  ["JW Player", "https://cdn.jwplayer.com/players/abc123-abc456.html"],
  ["Kaltura", "https://www.kaltura.com/p/123/embedPlaykitJs/uiconf_id/456?entry_id=1_sample"],
  ["PeerTube", "https://video.example.test/videos/embed/7980b81e-e5f5-47d4-bba9-db413c6aa748"],
];

for (const [label, input, href = input] of samples) {
  assert.deepEqual(reference(input, base), { label, href });
}
const privateVimeo = "https://player.vimeo.com/video/123456?h=sample";
assert.equal(reference(privateVimeo, base).href, privateVimeo);
assert.equal(reference("https://open.iqiyi.com/developer/player_js/coopPlayerIndex.html?accessToken=sample", base).href, base);
assert.deepEqual(reference("/media/lesson.mp4", base, { native: true }), { href: "https://example.test/media/lesson.mp4", label: "Video" });
assert.equal(reference("blob:https://example.test/sample", base, { native: true }).href, base);
assert.equal(reference("/player", base, { explicit: true }).href, "https://example.test/player");
for (const url of ["about:blank", "javascript:alert(1)", "file:///local.mp4", "https://user:password@youtu.be/example",
  "https://www.youtube.com.example.test/embed/example", "https://player.bilibili.com/player.html",
  "https://www.twitch.tv/directory", "https://www.instagram.com/p/abc/embed/", "https://maps.example.test/embed/123"]) {
  assert.equal(reference(url, base), null, url);
}
console.log(`Checked ${samples.length} video services and generic media fallbacks.`);
