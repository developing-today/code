#!/bin/bash
echo "Registering lane..."
fleet agent enroll --kind openchamber --name oc-code-02 --groups opencode,openchamber
fleet bridge hello --agent oc-code-02 --groups opencode,openchamber
fleet bridge inbox --agent oc-code-02 --commands --take