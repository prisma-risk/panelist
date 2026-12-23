// SPDX-License-Identifier: Apache-2.0
// Storage preserves even misencoded variable controls. Exercise interpolation too.
const { chromium } = require("playwright-core");
const assert = require("node:assert/strict");

async function verifyControls(page, base, uid) {
  await page.goto(new URL("/d/" + uid + "/variable-controls", base).href);
  const panel = page.getByText("Environment = production. Region = north,west.", { exact: true });
  await panel.waitFor({ timeout: 30000 });
  const controls = page.getByRole("combobox");
  await controls.first().waitFor();
  assert.equal(await controls.count(), 1, "Only the region selector should be visible");
  await controls.click();
  await page.getByText("south", { exact: true }).click();
  await page.getByText("Environment = production. Region = south.", { exact: true }).waitFor();
  console.log("PASS: hidden control, literal comma and selection change");
}

async function verifyLayout(page, base) {
  await page.goto(new URL("/d/v2-checkout-dynamic/checkout", base).href);
  const tab = page.getByRole("tab", { name: "Details", exact: true });
  await tab.waitFor();
  const region = page.getByRole("combobox").first();
  await region.click();
  await page.getByText("east", { exact: true }).click();
  await tab.waitFor({ state: "hidden" });
  await region.click();
  await page.getByText("west", { exact: true }).click();
  await tab.click();
  await page.getByText("Runbook", { exact: true }).click();
  await page.getByText("Check the runbook.", { exact: true }).waitFor();
  console.log("PASS: V2 conditional tab, nested row and panel content");
}

async function verify(base, release) {
  const browser = await chromium.launch({ channel: "chrome" });
  try {
    const page = await browser.newPage();
    await verifyControls(page, base, "variable-controls");
    if (release === "13.0.2") {
      await verifyControls(page, base, "v2-variable-controls");
      await verifyLayout(page, base);
    }
  } finally {
    await browser.close();
  }
}

verify(process.argv[2], process.argv[3]).catch(error => {
  console.error(error);
  process.exitCode = 1;
});
