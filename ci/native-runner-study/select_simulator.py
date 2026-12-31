"""Select an available simulator matching the chosen Xcode SDK."""

import json
import sys


def select(family, sdk_version, devices_by_runtime):
    runtime = "com.apple.CoreSimulator.SimRuntime.iOS-" + sdk_version.replace(".", "-")
    candidates = [
        (device["name"], device["udid"])
        for device in devices_by_runtime.get(runtime, [])
        if device.get("isAvailable") and device["name"].startswith(family)
    ]
    if not candidates:
        raise ValueError(f"No available {family} simulator for iOS SDK {sdk_version}")
    return min(candidates)[1]


if __name__ == "__main__":
    print(select(sys.argv[1], sys.argv[2], json.load(sys.stdin)["devices"]))
