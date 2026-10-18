// Carbonian: the shell draws the window frame. With its tabs in the title bar Firefox keeps
// drawing its own (with a shadow that misaligns it in a tmux pane); this way GTK asks the
// shell for server-side decoration and the window lines up with the frame.
pref("browser.tabs.inTitlebar", 0);

// The browser opens on Carbonian's own page (the site, a copy shipped with the theme).
pref("browser.startup.homepage", "file:///usr/share/carbonian/site/index.html");
pref("browser.startup.page", 1);
// no welcome tour and no privacy-notice tab on a new profile: the start page is the first thing
pref("browser.aboutwelcome.enabled", false);
pref("startup.homepage_welcome_url", "");
pref("startup.homepage_welcome_url.additional", "");
pref("browser.startup.homepage_override.mstone", "ignore");
pref("datareporting.policy.firstRunURL", "");
