import { answerTo } from "./answer.svelte.js";
import * as api from "./api.js";
import { dayFrom } from "./format.js";

/**
 * The day typed in a picker's box, `text()`: in `dayFrom`'s words (`tom`, `fri`, `+3`) as of
 * `now()`, any other as the engine reads it (`api.readDay`), through `answerTo`. Made while a
 * component starts, as its `$effect` asks.
 *
 * `read` is YYYY-MM-DD, "" for none, null when it isn't a day, and undefined while the engine
 * reads it. `settled()` gives the answer for the latest text, or undefined when more was typed
 * while it was read.
 */
export function typedDay(text, now) {
  const typed = answerTo(() => [text().trim(), now()], ([t, n]) => Promise.resolve(dayFrom(t, n) ?? api.readDay(t)));
  const day = (answer) => answer && (answer.error ? null : answer.value);
  return {
    get read() {
      return day(typed.now);
    },
    settled: async () => day(await typed.settled()),
  };
}
