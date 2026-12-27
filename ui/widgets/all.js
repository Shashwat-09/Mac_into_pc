// Every kind of widget, in the order of the gallery.
import { add } from "./kit.js";
import { batteries } from "./faces/batteries.js";
import { calendar } from "./faces/calendar.js";
import { clock, world } from "./faces/clock.js";
import { date, daylight, flip, instant, moon, record, water, words, year } from "./faces/drawn.js";
import { events } from "./faces/events.js";
import { files } from "./faces/files.js";
import { music } from "./faces/music.js";
import { notes } from "./faces/notes.js";
import { photos } from "./faces/photos.js";
import { rates } from "./faces/rates.js";
import { reminders } from "./faces/reminders.js";
import { screen } from "./faces/screen.js";
import { shortcuts } from "./faces/shortcuts.js";
import { system } from "./faces/system.js";
import { weather } from "./faces/weather.js";
add(batteries, calendar, events, clock, world, flip, date, year, moon, daylight, weather, rates, files, music, record, notes, words, photos, instant, reminders, water, screen, shortcuts, system);
