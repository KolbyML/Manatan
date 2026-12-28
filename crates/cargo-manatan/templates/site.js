// Every page works without this file. It adds search, sharing and install help.
{
  const all = (query) => [...document.querySelectorAll(query)];
  const copy = async (button, text) => {
    const label = button.querySelector("span") ?? button;
    const before = (label.dataset.label ??= label.textContent);
    try {
      await navigator.clipboard.writeText(text);
      label.textContent = "Copied";
    } catch {
      prompt("Copy this", text);
      return;
    }
    setTimeout(() => (label.textContent = before), 1800);
  };
  for (const button of all("[data-copy]")) {
    button.disabled = false;
    button.addEventListener("click", () => copy(button, button.dataset.copy));
  }

  const url = document.querySelector("link[rel=canonical]").href;
  for (const button of all("[data-share]")) {
    button.hidden = false;
    button.addEventListener("click", async () => {
      if (!navigator.share || matchMedia("(pointer: fine)").matches) return copy(button, url);
      try {
        await navigator.share({ title: button.dataset.share, url });
      } catch (error) {
        if (error.name !== "AbortError") copy(button, url);
      }
    });
  }

  // Browsers never report a missing app. Offer help if this page stays open.
  const help = document.querySelector("dialog");
  for (const link of all("a[data-open]")) {
    link.addEventListener("click", () => {
      const timer = setTimeout(() => {
        if (document.visibilityState === "visible" && !help.open) help.showModal();
      }, 1800);
      const left = () => document.hidden && clearTimeout(timer);
      document.addEventListener("visibilitychange", left, { once: true });
      addEventListener("pagehide", () => clearTimeout(timer), { once: true });
    });
  }

  const tools = document.querySelector("[data-tools]");
  if (tools) {
    const cards = all("[data-kind]");
    const input = tools.querySelector("input");
    const chips = [...tools.querySelectorAll(".chips button")];
    const none = document.querySelector(".none");
    let kind = "";
    const fold = (text) => text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
    const apply = () => {
      const words = fold(input?.value ?? "").split(/\s+/).filter(Boolean);
      let shown = 0;
      for (const card of cards) {
        const text = fold(card.textContent);
        card.hidden = !((!kind || card.dataset.kind === kind) && words.every((w) => text.includes(w)));
        if (!card.hidden) shown++;
      }
      none.hidden = shown > 0;
    };
    for (const part of tools.querySelectorAll("[hidden]")) part.hidden = false;
    input?.addEventListener("input", apply);
    for (const chip of chips) {
      chip.addEventListener("click", () => {
        kind = chip.value;
        for (const other of chips) other.setAttribute("aria-pressed", String(other === chip));
        apply();
      });
    }
    apply();
  }
}
