import { untrack } from "svelte";

/**
 * An engine answer kept with the question it answers, and drawn only while that question is the
 * one on screen. `question()` is what is asked, as plain data, or null for nothing to ask; `ask(q)`
 * promises its answer. `now` is the answer to the question on screen: `{ value }`, `{ error }` when
 * the ask failed, or undefined while it is out (or nothing is asked). An answer to an earlier
 * question is never drawn. `had` is an answer already in hand, `{ to, value }`, drawn while its
 * question `to` is the one on screen. Made while a component starts, as its `$effect` asks.
 */
export function answerTo(question, ask, had = null) {
  const on = $derived(question());
  const key = $derived(JSON.stringify(on));
  let got = $state(had ? { to: JSON.stringify(had.to), value: had.value } : null);
  let asked = 0;
  $effect(() => {
    const [asking, to] = [on, key];
    const mine = ++asked;
    if (asking === null) return;
    untrack(() => ask(asking)).then(
      (value) => mine === asked && (got = { to, value }),
      (error) => mine === asked && (got = { to, error }),
    );
  });
  const now = $derived(on !== null && got?.to === key ? got : undefined);
  return {
    get now() {
      return now;
    },
  };
}
