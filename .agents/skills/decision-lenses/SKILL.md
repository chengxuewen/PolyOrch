---
name: decision-lenses
description: "Three lenses are ALWAYS ON whenever options are presented for a choice: community/mainstream practice (with an evidence-caliber column), long-term evolution across version horizons, and the most-reasonable-option stand. Use when the user says '社区/主流项目做法?', '长远考虑', '最合理优雅方案?' or 'community practice', 'long-term', 'most reasonable option', or when any A/B/C option set is presented for a ruling." # c1:allow:trigger
---

# decision-lenses — The Three Default Lenses on Any Option Set

> Born from a live-session complaint (D63): the user re-typed the same three prompts at
> every adjudication because the lenses were opt-in follow-ups. This skill makes them
> default-on. The trigger phrases stay as a manual fallback: if a lens was omitted, the
> phrase summons it.

## The Three Lenses (default-on, not opt-in)

Every message that presents options for a choice -- an adjudication, a dependency pick, a
design A/B/C, a "which one should we use" -- carries all three lenses or names why one is
empty:

1. **Community / mainstream practice**: a comparison table of what real projects do,
   WITH an evidence-caliber column separating in-repo first-hand (verified docs, repo
   anchors `file:line`), live-web first-hand (URL + date + whether a snippet or the full
   page was read), and model knowledge. **Live web research is mandatory whenever web
   search is available**: do not substitute model memory for a search you could have run.
   Only when web search is actually unavailable may model knowledge carry the table; say
   that unavailability explicitly once per session and mark every such row. Never present
   model-memory citations as first-hand.
2. **Long-term account**: each option's evolution across this repo's horizons (v1/v2/v3+
   per the contract and roadmap) -- what it locks in now, what it costs to reverse later,
   where it breaks under growth. An option that only looks good at today's scale gets
   named as such.
3. **Most-reasonable-option stand**: an explicit recommendation with a one-line reason.
   Where there is no real discretion, say "no-contest" and fix it immediately instead of
   staging a fake choice.

## Where the Lenses Apply

- `adjudication-walkthrough`: every adjudication carries the lenses by default (its
  rule 5 points here). The lenses are content requirements; the seven-part template and
  one-at-a-time protocol still govern the presentation.
- Any ad-hoc option presentation outside a formal adjudication (dependency choice,
  config pick, library A vs B).
- `expert-panel-review` roles use the lenses as their shared baseline -- the panel's
  findings each declare their evidence caliber.

## Trigger Phrases (the manual fallback)

When a lens was omitted and the user summons it, the phrase routes HERE:

- "社区\主流项目做法?" <!-- c1:allow:trigger --> / "community practice" -> re-present
  the option set with lens 1 only; same options, no new ones.
- "长远考虑" / "最合理优雅方案?" <!-- c1:allow:trigger --> / "long-term" / "most
  reasonable" -> lens 2 (and 3 if missing), presented before the recommendation.

Each fallback re-presentation is ONE message about the SAME option set -- it is not a new
adjudication and not scope creep.

## Relations to Other Skills

- `adjudication-walkthrough`: the protocol skill (one at a time, seven parts); this
  skill supplies the always-on content lenses its rule 5 requires.
- `think-before-act`: the decision gate (whether to ask at all) -- lenses apply once
  options are being presented.
- `source-driven-development`: lens 1's first-hand evidence comes from that skill's
  verification discipline; cite what was actually opened, not what is remembered.

## Live-web evidence rule (mandatory when web search is available)

- Every adjudication or option set carrying the community lens runs live web search for
  the mainstream practice of the options before the message is sent.
- Each live-web row records URL, date checked, and whether only a search snippet or the
  full page was opened. Snippet-only rows are live-web evidence of weaker caliber.
- Model knowledge is a fallback only when web search is actually unavailable; declare
  that once per session and label every model-knowledge row.
- If no public mainstream example exists, say so plainly instead of inventing one.

## Anti-Patterns (forbidden)

| Anti-pattern | Correct behavior |
|---|---|
| Community table without an evidence-caliber column | Every row declares in-repo first-hand vs live-web first-hand (URL/date/snippet-or-page) vs model knowledge |
| Skipping available web research and falling back to model knowledge | Run live web search for every community lens when web search is available; disclose only actual unavailability |
| Model-memory claims presented as verified | Caliber column honest; live-web rows name URL/date; model-knowledge rows are labelled and allowed only when search unavailable |
| Long-term analysis with no horizon anchor | Name the versions/years the claim rests on |
| "Recommendation withheld to stay neutral" | Lens 3 always takes a stand or declares no-contest |
| Lens content re-typed by the user every time | The lenses are default-on; the phrases are a fallback, not the interface |
