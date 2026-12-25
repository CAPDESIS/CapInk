# A path filter can leave a docs-only promotion with just the optional mirror.
require "yaml"

workflow = YAML.safe_load(File.read(File.expand_path("../.github/workflows/ci.yml", __dir__)))
# Psych also reads an unquoted YAML 1.1 "on" key as true.
events = workflow.fetch("on") { workflow.fetch(true) }
%w[push pull_request].each do |event|
  unless events.fetch(event) == { "branches" => ["main"] }
    abort "CI must cover every #{event} targeting main, including documentation changes"
  end
end

# Exercise the shell commands with isolated input. A successful grep -q can
# close a pipe before the producer finishes and mask a match under pipefail.
require "open3"
require "tmpdir"

steps = workflow.fetch("jobs").fetch("security").fetch("steps")
def check(steps, name, setup, expected, input = "")
  step = steps.find { |item| item["name"] == name }
  Dir.mktmpdir do |dir|
    _, _, status = Open3.capture3("bash", "-c", setup + "\n" + step.fetch("run"),
                                  stdin_data: input, chdir: dir)
    abort "#{name}: unexpected result for #{setup} (#{input.bytesize} bytes)" unless status.success? == expected
  end
end

tree = "Enforce banned heavy-crate exclusion in capink"
check(steps, tree, "cargo() { cat; }", true, "capink v1\n")
check(steps, tree, "cargo() { cat; }", false, "tokio v1\n" + "allowed v1\n" * 50_000)
check(steps, tree, "cargo() { :; }", false)
check(steps, tree, "cargo() { return 2; }", false)
check(steps, tree, "cargo() { echo capink; }; grep() { return 2; }", false)

["Enforce MITRE T1056.001 keylogger/hook guard", "Verify zero deprecated .com domain references"].each do |name|
  # Only status 1 means that the search completed and found no matches.
  [0, 1, 2, 128].each do |code|
    check(steps, name, "git() { return #{code}; }", code == 1)
  end
end

# Run the actual coverage gate. Just below the minimum, the displayed
# percentage rounds up. The raw counts must still fail the check.
coverage = workflow.fetch("jobs").fetch("coverage").fetch("steps")
gate = coverage.find { |step| step["name"]&.start_with?("Per-module line-coverage floors") }
def check_floor(gate, os, report, expected)
  Dir.mktmpdir do |dir|
    File.write(File.join(dir, "lcov.info"), report)
    script = gate.fetch("run").gsub('${{ matrix.os }}', os)
    _, _, status = Open3.capture3({ "GITHUB_STEP_SUMMARY" => "summary" }, "bash", "-c", script, chdir: dir)
    abort "unexpected #{os} coverage result for #{report.inspect}" unless status.success? == expected
  end
end

def record(file, hits, total)
  "SF:#{file}\nLF:#{total}\nLH:#{hits}\nend_of_record\n"
end

mac = "capink-platform/src/macos.rs"
check_floor(gate, "macos-latest", record(mac, 85, 100), true)
check_floor(gate, "macos-latest", record(mac, 21_249, 25_000), false)
check_floor(gate, "macos-latest", record(mac, 101, 100), false)
check_floor(gate, "macos-latest", record(mac, "85x", 100), false)
check_floor(gate, "macos-latest", record(mac, 0, 0), false)
check_floor(gate, "macos-latest", record("other-#{mac}", 90, 100), false)
check_floor(gate, "macos-latest", record(mac, 85, 100).delete_suffix("end_of_record\n"), false)
check_floor(gate, "macos-latest", record(mac, 85, 100) * 2, false)
check_floor(gate, "macos-latest", record(mac, 85, 100).gsub("\n", "\r\n"), true)
overlay = record('C:\src\windows\overlay.rs', 65, 100)
check_floor(gate, "windows-latest", overlay + record("windows/camera.rs", 60, 100), true)
check_floor(gate, "windows-latest", overlay + record("windows/camera.rs", 59, 100), false)
check_floor(gate, "windows-latest", overlay, false)
