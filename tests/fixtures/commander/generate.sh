#!/bin/sh
# Needs `npm install commander`. NODE_PATH points at its node_modules.
export COLUMNS=80
node app.js --help > root.txt
node app.js help init > init.txt
node app.js run --help > run.txt
