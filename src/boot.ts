const mode = new URLSearchParams(window.location.search).get("mode");
const root = document.getElementById("app")!;

if (mode === "calibration") {
  import("./calibration-overlay").then(({ mountCalibrationOverlay }) => {
    void mountCalibrationOverlay(root);
  });
} else {
  void import("./main");
}
