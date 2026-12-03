// 紹介サイトの共有用の画像（site/og.png と site/ja/og.png）を README のトップの絵から作る。
// 使い方: node tools/site/og.js （Playwright が要る）
const fs = require('fs');
const path = require('path');
const { chromium } = require('playwright');

const root = path.resolve(__dirname, '..', '..');
const jobs = [
  ['docs/readme/hero.svg', 'site/og.png'],
  ['docs/readme/hero.ja.svg', 'site/ja/og.png'],
];

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1200, height: 630 }, deviceScaleFactor: 1 });
  for (const [src, out] of jobs) {
    const svg = fs.readFileSync(path.join(root, src), 'utf8');
    // 1200x630 の暗い背景の真ん中に、960x420 の絵を幅いっぱいに置く
    await page.setContent(
      `<body style="margin:0;width:1200px;height:630px;background:#0b1018;display:flex;align-items:center;justify-content:center">` +
        `<div style="width:1160px">${svg.replace('<svg ', '<svg style="width:100%;height:auto;display:block" ')}</div></body>`,
    );
    // アニメーションが進んで、音符が画面に出ているところで撮る
    await page.waitForTimeout(2500);
    await page.screenshot({ path: path.join(root, out) });
    console.log(out);
  }
  await browser.close();
})();
