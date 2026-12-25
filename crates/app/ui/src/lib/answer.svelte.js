import { tick, untrack } from "svelte";

/**
 * An engine answer kept with the question it answers, and drawn only while that question is the
 * one on screen. `question()` is what is asked, as plain data, or null for nothing to ask; `ask(q)`
 * promises its answer. `now` is the answer to the question on screen: `{ value }`, `{ error }` when
 * the ask failed, or undefined while it is out (or nothing is asked). An answer to an earlier
 * question is never `now`. `last` is the last answer that came, for a view that keeps drawing it
 * while `now` is out: undefined before the first, and from when nothing is asked until the next
 * comes. A question asked again after nothing was has its answer from before as `now` meanwhile.
 * `settled()` waits for the answer to the question on screen and gives `now`, or undefined when
 * another question was asked meanwhile or the component is gone; `latest()` waits on through every
 * question asked meanwhile, and gives undefined when nothing is asked or the component is gone.
 * `had` is an answer already in hand, `{ to, value }`, drawn while its question `to` is the one on
 * screen. Made while a component starts, as its `$effect` asks.
 */
export function answerTo(question, ask, had = null) {
  const on = $derived(question());
  const key = $derived(JSON.stringify(on));
  let got = $state(had ? { to: JSON.stringify(had.to), value: had.value } : null);
  let cleared = $state(false);
  let gone = false;
  let asked = 0;
  let asking = Promise.resolve();
  $effect(() => {
    const [q, to] = [on, key];
    const mine = ++asked;
    if (q === null) return void (cleared = true);
    const came = (answer) => {
      if (mine !== asked) return;
      got = { to, ...answer };
      cleared = false;
    };
    asking = untrack(() => ask(q)).then(
      (value) => came({ value }),
      (error) => came({ error }),
    );
  });
  $effect(() => () => {
    gone = true;
  });
  const now = $derived(on !== null && got?.to === key ? got : undefined);
  async function settled() {
    // The effect asks the question on screen once pending effects run.
    await tick();
    // Once the component is gone nothing here updates any more, and no answer is for it.
    if (gone) return undefined;
    const to = key;
    await asking;
    return !gone && key === to ? now : undefined;
  }
  return {
    get now() {
      return now;
    },
    get last() {
      return cleared ? undefined : (got ?? undefined);
    },
    settled,
    async latest() {
      let answer;
      while (!gone && on !== null && (answer = await settled()) === undefined);
      return answer;
    },
  };
}
