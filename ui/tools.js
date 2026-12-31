"use strict";

// Small helpers for all pages of the window.

const MAC = navigator.platform.startsWith("Mac");
const WINDOWS = navigator.platform.startsWith("Win");
document.documentElement.classList.toggle("mac", MAC);

const $ = (id) => document.getElementById(id);

function make(tag, attributes = {}, ...children) {
  const node = document.createElement(tag);
  Object.assign(node, attributes);
  node.append(...children);
  return node;
}

/** The first press asks, the second one within a few seconds does it. */
function twice(button, key, action) {
  let timer = null;
  const reset = () => {
    timer = clearTimeout(timer) ?? null;
    button.textContent = t(key);
    button.classList.remove("sure");
  };
  button.addEventListener("click", () => {
    if (timer === null) {
      button.textContent = t(`${key}_sure`);
      button.classList.add("sure");
      timer = setTimeout(reset, 4000);
      return;
    }
    reset();
    action();
  });
  reset();
}
