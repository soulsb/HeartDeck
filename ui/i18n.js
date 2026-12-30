"use strict";

// Russian for Russian systems, English for everyone else. A switch comes with the
// first-run guide; until then the system language decides.
const TEXT = {
  ru: {
    status: {
      idle: "Источник не выбран",
      searching: "Ищу датчик…",
      connecting: "Подключаюсь…",
      connected: "Пульс идёт",
      no_contact: "Нет контакта с кожей",
      reconnecting: "Связь потеряна, переподключаюсь…",
      not_found: "Датчик не найден",
      bluetooth_off: "Bluetooth выключен",
      no_adapter: "Нет Bluetooth-адаптера",
      no_permission: "Нет разрешения на Bluetooth",
      unsupported: "Это не датчик пульса",
    },
    hint: {
      idle: "Выбери симулятор ниже.",
      no_contact: "Поправь датчик или смочи электроды. Пульс вернётся сам.",
      reconnecting: "Делать ничего не нужно: пульс вернётся, как только датчик снова появится.",
    },
    bpm: "уд/мин",
    battery: "Заряд датчика",
    source: "Источник пульса",
    simulator: "Симулятор",
    simulator_hint: "Показывает придуманный пульс, чтобы настроить окно без датчика.",
    scenario: { tour: "Всё по очереди", rest: "Покой", load: "Нагрузка", spike: "Скачок", dropout: "Обрыв связи" },
    turn_off: "Отключить",
    overlay: "Окно поверх игры",
    overlay_show: "Показывать окно",
    overlay_edit: "Передвинуть и растянуть",
    overlay_done: "Готово",
    overlay_reset: "Вернуть в угол",
    overlay_hotkey: "Включить и закончить настройку можно прямо в игре:",
    overlay_hotkey_failed: "Эту комбинацию уже заняла другая программа, пользуйся кнопкой:",
    overlay_note: "Игра должна работать в режиме «без рамки» или в окне. Клики проходят сквозь окно в игру.",
    drag: "Тащи, угол тяни",
  },
  en: {
    status: {
      idle: "No source selected",
      searching: "Looking for the sensor…",
      connecting: "Connecting…",
      connected: "Receiving heart rate",
      no_contact: "No skin contact",
      reconnecting: "Connection lost, reconnecting…",
      not_found: "Sensor not found",
      bluetooth_off: "Bluetooth is off",
      no_adapter: "No Bluetooth adapter",
      no_permission: "No Bluetooth permission",
      unsupported: "Not a heart rate sensor",
    },
    hint: {
      idle: "Pick the simulator below.",
      no_contact: "Adjust the sensor or wet the electrodes. The heart rate will come back by itself.",
      reconnecting: "Nothing to do: the heart rate returns as soon as the sensor is back.",
    },
    bpm: "bpm",
    battery: "Sensor battery",
    source: "Heart rate source",
    simulator: "Simulator",
    simulator_hint: "Shows a made-up heart rate so you can set up the overlay without a sensor.",
    scenario: { tour: "All in turn", rest: "Rest", load: "Workout", spike: "Spike", dropout: "Signal loss" },
    turn_off: "Turn off",
    overlay: "Overlay above the game",
    overlay_show: "Show the overlay",
    overlay_edit: "Move and resize",
    overlay_done: "Done",
    overlay_reset: "Back to the corner",
    overlay_hotkey: "Start and finish arranging right inside the game:",
    overlay_hotkey_failed: "Another program already uses this shortcut, use the button instead:",
    overlay_note: "Run the game in borderless or windowed mode. Clicks go through the overlay to the game.",
    drag: "Drag, pull corner",
  },
};

const LANG = navigator.language.toLowerCase().startsWith("ru") ? "ru" : "en";

/** `t("status.idle")`; missing text gives an empty string. */
function t(path) {
  return path.split(".").reduce((node, key) => node?.[key], TEXT[LANG]) ?? "";
}

document.documentElement.lang = LANG;
for (const node of document.querySelectorAll("[data-t]")) node.textContent = t(node.dataset.t);
