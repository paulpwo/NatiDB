import { call } from "./invoke";
import type { ThemeDef } from "./types";

export const listUserThemes = () => call<ThemeDef[]>("list_user_themes");

export const themesDir = () => call<string>("themes_dir");
