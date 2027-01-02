#!/bin/bash
# What a Debian or Ubuntu computer needs to build and test the app.
sudo apt-get update -qq
sudo apt-get install -y -qq libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev libasound2-dev libssl-dev patchelf rpm file \
  gstreamer1.0-plugins-base gstreamer1.0-plugins-good gstreamer1.0-plugins-bad gstreamer1.0-libav \
  ffmpeg pulseaudio pulseaudio-utils xvfb openbox xdotool x11-apps xterm imagemagick > /dev/null
