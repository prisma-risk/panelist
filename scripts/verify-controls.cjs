// SPDX-License-Identifier: Apache-2.0
// Storage preserves even misencoded variable controls. Exercise interpolation too.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");

async function verify(base) {
  const browser = await chromium.launch({ channel: "chrome" });
  try {
    const page = await browser.newPage();
    await page.goto(new URL("/d/variable-controls/variable-controls", base).href);
    const panel = page.getByText("Environment = production. Region = north,west.", { exact: true });
    await panel.waitFor({ timeout: 30000 });
    const controls = page.getByRole("combobox");
    await controls.first().waitFor();
    assert.equal(await controls.count(), 1, "Only the region selector should be visible");
    await controls.click();
    await page.getByText("south", { exact: true }).click();
    await page.getByText("Environment = production. Region = south.", { exact: true }).waitFor();
    console.log("PASS: hidden control, literal comma and selection change");
  } finally {
    await browser.close();
  }
}

verify(process.argv[2]).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
