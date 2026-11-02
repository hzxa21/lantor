import assert from "node:assert/strict";
import test from "node:test";
import { appendQuickReply, quickRepliesError } from "../src/quick-replies";
test("quick replies append without overwriting drafts or mentions", () => {
  assert.equal(appendQuickReply("", "继续"), "继续");
  assert.equal(appendQuickReply("@dev draft  ", "继续\n测试"), "@dev draft  \n继续\n测试");
  assert.equal(appendQuickReply("draft\n", "text"), "draft\ntext");
});
test("quick reply validation accepts clearing and Unicode boundaries", () => {
  assert.equal(quickRepliesError([]), null);
  assert.equal(quickRepliesError([{label:"🙂".repeat(40), body:"文".repeat(2000)}]), null);
  for(const replies of [Array(13).fill({label:"继续",body:"text"}), [{label:" ",body:"text"}], [{label:"text",body:"\n"}], [{label:"🙂".repeat(41),body:"text"}], [{label:"text",body:"文".repeat(2001)}]]) assert.ok(quickRepliesError(replies));
});
