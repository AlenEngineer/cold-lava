import { tick, untrack } from "svelte";

/**
 * An engine answer kept with the question it answers, and drawn only while that question is the
 * one on screen. `question()` is what is asked, as plain data, or null for nothing to ask; `ask(q)`
 * promises its answer. `now` is the answer to the question on screen: `{ value }`, `{ error }` when
 * the ask failed, or undefined while it is out (or nothing is asked). An answer to an earlier
 * question is never `now`. `last` is the last answer that came, for a view that keeps drawing it
 * while `now` is out: undefined before the first, and once nothing is asked. `settled()` waits for
 * the answer to the question on screen and gives `now`, or undefined when another question was
 * asked meanwhile; `latest()` waits on through every question asked meanwhile. `had` is an answer
 * already in hand, `{ to, value }`, drawn while its question `to` is the one on screen. Made while
 * a component starts, as its `$effect` asks.
 */
export function answerTo(question, ask, had = null) {
  const on = $derived(question());
  const key = $derived(JSON.stringify(on));
  let got = $state(had ? { to: JSON.stringify(had.to), value: had.value } : null);
  let asked = 0;
  let asking = Promise.resolve();
  $effect(() => {
    const [q, to] = [on, key];
    const mine = ++asked;
    if (q === null) return void (got = null);
    asking = untrack(() => ask(q)).then(
      (value) => mine === asked && (got = { to, value }),
      (error) => mine === asked && (got = { to, error }),
    );
  });
  const now = $derived(on !== null && got?.to === key ? got : undefined);
  async function settled() {
    // The effect asks the question on screen once pending effects run.
    await tick();
    const to = key;
    await asking;
    return key === to ? now : undefined;
  }
  return {
    get now() {
      return now;
    },
    get last() {
      return got ?? undefined;
    },
    settled,
    async latest() {
      let answer;
      while (on !== null && (answer = await settled()) === undefined);
      return answer;
    },
  };
}
