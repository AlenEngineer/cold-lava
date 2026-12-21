import * as api from "./api.js";
import { dayFrom } from "./format.js";

/**
 * The day typed in a picker's box, `text()`: in `dayFrom`'s words (`tom`, `fri`, `+3`) as of
 * `now()`, any other as the engine reads it (`api.readDay`). Only the answer to the latest text
 * counts. Made while a component starts, as its `$effect` asks.
 *
 * `read` is YYYY-MM-DD, "" for none, null when it isn't a day, and undefined while the engine
 * reads it. `settled()` gives `read` once it says what the box held when asked: still undefined
 * when more was typed since, and the engine is reading that.
 */
export function typedDay(text, now) {
  let read = $state("");
  let reading = Promise.resolve();
  let asked = 0;
  $effect(() => {
    const typed = text().trim();
    const mine = ++asked;
    read = undefined;
    reading = Promise.resolve(dayFrom(typed, now()) ?? api.readDay(typed)).then(
      (day) => mine === asked && (read = day),
      () => mine === asked && (read = null),
    );
  });
  return {
    get read() {
      return read;
    },
    settled: () => reading.then(() => read),
  };
}
