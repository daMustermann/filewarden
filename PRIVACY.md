# Privacy policy

Filewarden has no telemetry, no analytics, no crash reporting and no accounts. It
does not collect, store or send information about you, your files or how you use
it.

This program does not transfer information to other networked systems unless you
ask for it. The connections it can make are listed here, each with what starts it
and how to turn it off.

| Connection | When | What is sent | How to turn it off |
|---|---|---|---|
| **AI endpoint** (the address you configure: a local server such as llama.cpp, Ollama or LM Studio, or a remote service) | Only when you send a message or run an assistant tool; for a remote service, only after you allow it | Your prompt, the context you attach, and the tool results the model asks for: file names, listings and the document or image excerpts it reads. A local endpoint stays on your PC | Clear the endpoint, or keep remote endpoints blocked in the assistant's options |
| **Updates** from GitHub | Automatic updates are switched off in this build. When a future build enables them: every two hours while the option is on, and when you press "Check for updates" | An ordinary request for the release list, then the download | Keep "Download updates automatically" off |
| **Add-on catalogue and themes** from GitHub (`raw.githubusercontent.com/daMustermann/filewarden`) | When you open Settings › Add-ons or the theme list, and when you install a theme | An ordinary request for the list and the theme file you install | Do not open those pages |
| **Add-on programs** from the GitHub releases named in the catalogue (currently `gelenmedya/hyperdownload`, `gelenmedya/hypertask` and `gelenmedya/inalterm`) | Only when you install an add-on | The request for the installer you chose, its checksum and the file itself | Do not install that add-on |
| **Weather in the Dock** from Open-Meteo (`api.open-meteo.com`, `geocoding-api.open-meteo.com`) | Only when the experimental Dock is on AND you typed a city, or turned on "Use my location" (both off by default); every 30 minutes | The city you typed, or your position rounded to about a kilometre | Leave the city empty and "Use my location" off |
| **Web search** in HyperSearch | Only when you pick "Search the web" | Your search text, to the search engine you chose, in your browser | Do not pick a web result |
| **Ferry** (files to your other computers) | Only when you turn Ferry on (off by default) | Device discovery and the files you send, on your local network only, directly between your devices | Leave Ferry off |
| **Links** (GitHub, the documentation pages) | Only when you click them | Your browser opens the page | Do not click them |

Network folders, FTP servers and phones you open are reached because you opened
them, with the credentials you gave Windows or the app.

## API keys and settings

API keys are encrypted for your Windows account with DPAPI and stored in
`ai_keys.dat` in the settings folder. They are never written to `settings.toml`.
Other settings are stored unencrypted in the settings folder, under
`%APPDATA%\filewarden` unless you set `FILEWARDEN_CONFIG_DIR`. Chat lines, plans
and applied state are memory-only: closing the window or restarting clears them.

## Third parties

When one of the connections above is used, that service's own privacy policy
applies: your AI provider, [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement),
[Open-Meteo](https://open-meteo.com/en/terms#privacy), and the search engine you
chose in Settings.

## Uninstalling

Remove Filewarden with Windows Settings › Apps › Installed apps › Filewarden ›
Uninstall. Your settings stay in `%APPDATA%\filewarden` until you delete that
folder. Anything Filewarden changed in Windows on your request (default file
manager, Open / Save dialogs, the Dock) is given back when you turn it off in
Settings.

Questions: open an issue at <https://github.com/daMustermann/filewarden/issues>.
