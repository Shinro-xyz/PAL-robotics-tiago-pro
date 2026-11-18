//! The ROS environment a TIAGo slot's child needs, and the wrapper that gives it.
//!
//! # Why this exists
//!
//! The supervisor module `execve`s its child with **exactly** the environment bytes
//! its configuration carries and inherits nothing (`lekiwi-supervisor/src/demo.rs`,
//! `CHILD_ENVIRONMENT`: "the module passes the bytes of its own configuration copy
//! to `execve(2)` and inherits nothing"). That is the right contract — a config is
//! a deployment, and a deployment that read the ambient shell would be different
//! on every host — but it means a ROS child gets nothing by default.
//!
//! PAL's own launch files never cared, because they were always started from a
//! shell that had run `. /opt/ros/humble/setup.bash`: `/pal_entrypoint.sh` sources
//! it and then `exec`s the container's command. A slot child is not that shell.
//! Without `AMENT_PREFIX_PATH`, `PYTHONPATH` and `LD_LIBRARY_PATH`, `ros2` starts
//! (its shebang is absolute) and then fails to import `ament_index_python`, so every
//! ROS-shaped slot would `exec` successfully and die a second later — which a
//! `restart_bound` of 3 would turn into three identical deaths and a fault.
//!
//! # The shape of the fix
//!
//! One deployed file, committed with the other children of a deployment (the same
//! rule as the stub child, `demo.rs::write_deployed_stub_child`): a wrapper that
//! sources PAL's own setup and `exec`s the command it is given. The slot's argv
//! then starts with the wrapper, and the command it declares stays readable in the
//! Plan's manifest.
//!
//! Two environment entries are declared in every ROS slot and nothing else is
//! inherited: `PATH` (the wrapper is `#!/bin/bash`, and the nodes it starts look
//! tools up by name) and `HOME` (ROS writes `~/.ros/log` and refuses to start if it
//! cannot). Everything else comes from the setup script, which is PAL's own answer
//! to the same question.

use std::path::{Path, PathBuf};

/// The setup script the container's entrypoint sources, and therefore the one the
/// wrapper sources. Named here rather than inlined so the one place the demo
/// depends on the image's layout is a named constant.
pub const ROS_SETUP: &str = "/opt/ros/humble/setup.bash";

/// Where the wrapper is written, relative to the deployment root.
///
/// Relative to the deployment, not to this crate, for the reason T068 gives for
/// the stub child: a deployment is one directory a caller can move, and a Plan
/// names the child that sits next to it.
pub const WRAPPER_RELATIVE: &str = "child/ros-env.sh";

/// The mode the wrapper is given: it is executed by the module, so it must be
/// executable by the deployment's owner. 0o755 mirrors the stub child's.
pub const WRAPPER_MODE: u32 = 0o755;

/// The wrapper's text. `exec` rather than a subshell, so the process the module
/// forked *is* the node tree's root and the stop signal reaches PAL's launch,
/// not a shell that might or might not forward it.
///
/// `set -e` and **not** `set -eu`. ROS's own `setup.bash` reads variables it does not
/// require to be set (`AMENT_TRACE_SETUP_FILES` among them), so `set -u` makes the source
/// line itself a fatal error — measured in the container on 18 Nov: every ROS child died at
/// line 8 of the setup script, the module counted three identical exits and gave up, and the
/// slot still read `ACTIVE` (a slot's state is not its module's health). `set -e` keeps the
/// fail-fast property without turning an ordinary unset variable into one.
pub const WRAPPER_BODY: &str = "\
#!/bin/bash
# Written by tiago-plan (demo-b/cake/src/ros.rs). Sources the ROS distribution the
# rest of the container uses and then becomes the command it was given. The
# supervisor module inherits no environment, so this file is where a slot's child
# gets one.
#
# `set -e` deliberately, and never `set -u`: setup.bash reads variables it does not
# require, and `-u` turns that into a fatal error before the command ever runs.
set -e
. /opt/ros/humble/setup.bash
exec \"$@\"
";

/// `PATH` for a slot child: the directories the image's own shell has, without the
/// caller's additions. A node that needs a tool not on this path needs a config
/// change, which is the point of writing it down.
pub const CHILD_PATH: &str = "PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin";

/// `HOME` for a slot child. The image runs as root with `HOME=/root`, and ROS 2
/// creates `~/.ros/log` on first use.
pub const CHILD_HOME: &str = "HOME=/root";

/// Write the wrapper into `out_dir` and return its absolute path.
///
/// Written unconditionally on every build, like the stub child: a deployment then
/// always carries the file its Plans name, whatever host built it, and a second
/// build into the same directory rewrites identical bytes (the content is a
/// constant, so the write cannot make two builds of one Plan disagree).
///
/// # Errors
/// When the directory cannot be created, the file cannot be written, or the mode
/// cannot be set — each named with the path it concerns.
pub fn write_wrapper(out_dir: &Path) -> Result<PathBuf, String> {
    let path = out_dir.join(WRAPPER_RELATIVE);
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    std::fs::write(&path, WRAPPER_BODY)
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    std::fs::set_permissions(
        &path,
        std::os::unix::fs::PermissionsExt::from_mode(WRAPPER_MODE),
    )
    .map_err(|e| format!("cannot make {} executable: {e}", path.display()))?;
    Ok(path)
}

/// The argv a ROS slot's child is started with: the wrapper, then the command.
///
/// `argv[0]` of the resulting vector is the wrapper, which is what the kernel
/// executes; the command the slot declares is `argv[1..]` and stays readable in the
/// manifest and in a process table.
#[must_use]
pub fn wrapped_argv(wrapper: &Path, argv: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(argv.len() + 1);
    out.push(wrapper.display().to_string());
    out.extend(argv.iter().cloned());
    out
}
