import assert from "node:assert/strict";
import { mkdtemp, mkdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { build, preview } from "vite";
import react from "@vitejs/plugin-react";
import { chromium, devices } from "playwright";
const directory = await mkdtemp(join(tmpdir(),"lantor-quick-replies-"));
let server, browser;
try {
  const config = { configFile:false, logLevel:"silent", root:resolve("tests/fixtures/quick-replies"), publicDir:false,
    plugins:[react()], build:{outDir:directory} };
  await build(config);server=await preview({...config,preview:{host:"127.0.0.1",port:0}});
  browser=await chromium.launch();
  for(const mobile of [false,true]) {
    const context=await browser.newContext(mobile?devices["iPhone 14"]:{viewport:{width:1280,height:900}});
    const page=await context.newPage();page.setDefaultTimeout(8000);const errors=[];page.on("pageerror",e=>errors.push(e.message));
    await page.goto(`http://127.0.0.1:${server.httpServer.address().port}`);
    const click=name=>(name === "Save" ? page.getByRole("dialog") : page).getByRole("button",{name,exact:true}).click();
    await click("Edit quick replies");
    await click("Add quick reply");
    assert.equal(await page.getByRole("dialog").getByRole("button",{name:"Save",exact:true}).isDisabled(),true);
    await page.getByLabel("Quick reply 1 label",{exact:true}).fill("继续");
    await page.getByLabel("Quick reply 1 text",{exact:true}).fill("@dev 请继续\n完成后汇报");
    await click("Add quick reply");
    await page.getByLabel("Quick reply 2 label",{exact:true}).fill("检查");
    await page.getByLabel("Quick reply 2 text",{exact:true}).fill("Run the tests");
    await click("Move quick reply 2 up");await click("Save");
    const buttons=page.getByRole("group",{name:"Quick replies"}).getByRole("button");
    assert.deepEqual(await buttons.allTextContents(),["检查","继续"]);
    const input=page.locator(".composer textarea");
    await input.fill("保留这段草稿");await click("继续");
    assert.equal(await input.inputValue(),"保留这段草稿\n@dev 请继续\n完成后汇报");
    assert.equal(await page.getByLabel("Sent count").textContent(),"0");
    await click("Toggle thread");await click("继续");
    assert.equal(await page.locator(".reply-composer textarea").inputValue(),"@dev 请继续\n完成后汇报");
    assert.equal(await page.getByLabel("Sent count").textContent(),"0");
    await click("Switch channel");assert.deepEqual(await buttons.allTextContents(),["其他频道"]);
    await click("Switch channel");assert.deepEqual(await buttons.allTextContents(),["检查","继续"]);
    await page.reload();assert.deepEqual(await buttons.allTextContents(),["检查","继续"]);
    await click("Toggle save failure");await click("Edit quick replies");
    await page.getByLabel("Quick reply 1 label",{exact:true}).fill("修改后");
    await page.getByRole("button",{name:"Background refresh",exact:true}).evaluate(button=>button.click());
    assert.equal(await page.getByLabel("Quick reply 1 label",{exact:true}).inputValue(),"修改后");
    await click("Save");
    await page.getByRole("alert").filter({hasText:"Server unavailable"}).waitFor();
    assert.equal(await page.getByLabel("Quick reply 1 label",{exact:true}).inputValue(),"修改后");
    await page.keyboard.press("Escape");await page.getByRole("dialog").waitFor({state:"detached"});await click("Toggle save failure");await click("Edit quick replies");
    assert.equal(await page.getByLabel("Quick reply 1 label",{exact:true}).inputValue(),"检查");
    if(process.env.LANTOR_UI_SCREENSHOTS){await mkdir(process.env.LANTOR_UI_SCREENSHOTS,{recursive:true});await page.screenshot({path:join(process.env.LANTOR_UI_SCREENSHOTS,`quick-replies-settings-${mobile?"mobile":"desktop"}.png`)});}
    await click("Remove quick reply 2");await click("Remove quick reply 1");await click("Save");
    assert.equal(await page.getByRole("group",{name:"Quick replies"}).count(),0);
    assert.deepEqual(errors,[]);await context.close();console.log(`${mobile?"mobile":"desktop"}: channel settings, ordering, root/thread insertion, draft preservation, channel isolation, persistence, failed save and clear passed`);
  }
} finally {await browser?.close();await server?.httpServer.close();await rm(directory,{recursive:true,force:true});}
