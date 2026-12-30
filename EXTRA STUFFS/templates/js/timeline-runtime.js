/* Shared deterministic GSAP runtime.
   Everything here writes absolute tween values at absolute times on the paused master timeline.
   No wall-clock state, no unseeded randomness, no DOM measurement. */
(function () {
  "use strict";

  function mulberry32(seed) {
    var state = seed >>> 0;
    return function next() {
      state = (state + 0x6D2B79F5) | 0;
      var t = Math.imul(state ^ (state >>> 15), 1 | state);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
  }

  function hashString(text) {
    var h = 2166136261;
    for (var i = 0; i < text.length; i += 1) {
      h ^= text.charCodeAt(i);
      h = Math.imul(h, 16777619);
    }
    return h >>> 0;
  }

  function has(list, value) {
    return Array.isArray(list) && list.indexOf(value) !== -1;
  }

  function impactTime(beat, start, stop) {
    var span = stop - start;
    var offset = Math.min(0.08, span * 0.15);
    if (beat.templateId === "whip-action") offset = Math.min(0.04, span * 0.1);
    if (beat.templateId === "pattern-interrupt") offset = Math.min(0.38, span * 0.24);
    // Leave room for the flash and the chime entrance before the clip ends.
    return Math.min(start + offset, Math.max(start + 0.02, stop - 0.30));
  }

  function animateCamera(tl, world, preset, start, stop) {
    if (!world) return;
    var duration = Math.max(0.12, stop - start);
    var from = { x: 0, y: 0, scale: 1.04, rotation: 0 };
    var end = { x: 0, y: -22, scale: 1.15, rotation: 0, duration: duration, ease: "sine.inOut" };

    if (preset === "dolly-out") {
      from = { x: 0, y: -20, scale: 1.16, rotation: 0 };
      end = { x: 0, y: 0, scale: 1.04, rotation: 0, duration: duration, ease: "sine.inOut" };
    } else if (preset === "pan-left") {
      from = { x: 56, y: 0, scale: 1.1, rotation: 0 };
      end = { x: -56, y: 0, scale: 1.1, rotation: 0, duration: duration, ease: "sine.inOut" };
    } else if (preset === "pan-right") {
      from = { x: -56, y: 0, scale: 1.1, rotation: 0 };
      end = { x: 56, y: 0, scale: 1.1, rotation: 0, duration: duration, ease: "sine.inOut" };
    } else if (preset === "tilt-up") {
      from = { x: 0, y: 52, scale: 1.09, rotation: 0 };
      end = { x: 0, y: -52, scale: 1.09, rotation: 0, duration: duration, ease: "sine.inOut" };
    } else if (preset === "tilt-down") {
      from = { x: 0, y: -52, scale: 1.09, rotation: 0 };
      end = { x: 0, y: 52, scale: 1.09, rotation: 0, duration: duration, ease: "sine.inOut" };
    } else if (preset === "zoom-punch") {
      from = { x: 0, y: 0, scale: 1.03, rotation: 0 };
      end = { x: 0, y: -16, scale: 1.18, rotation: 0, duration: duration, ease: "power3.out" };
    } else if (preset === "handheld-bob") {
      from = { x: -12, y: -12, scale: 1.08, rotation: -1.0 };
      end = { x: 12, y: 10, scale: 1.1, rotation: 1.0, duration: duration, ease: "sine.inOut" };
    } else if (preset === "freeze-tilt") {
      from = { x: 0, y: 0, scale: 1.06, rotation: -2.4 };
      end = { x: 0, y: -12, scale: 1.12, rotation: 1.8, duration: duration, ease: "power2.out" };
    }
    tl.fromTo(world, from, end, start);
  }

  function animateTemplate(tl, root, beat, start, stop, rng) {
    var span = Math.max(0.12, stop - start);
    var commonDuration = Math.max(0.1, span);
    var template = beat.templateId;
    var el;
    var impact = impactTime(beat, start, stop);

    if (template === "hero-dolly") {
      el = root.querySelector(".layer-props");
      if (el) {
        tl.fromTo(el, { x: 0, y: 10 }, { x: 0, y: -10, duration: commonDuration, ease: "sine.inOut" }, start);
      }
      el = root.querySelector(".badge-meter-fill");
      if (el && start + 0.1 + commonDuration * 0.86 <= stop + 0.0001) {
        tl.fromTo(el, { scaleX: 0.06 }, { scaleX: 1, duration: commonDuration * 0.86, ease: "power1.inOut" }, start + 0.1);
      }
    } else if (template === "whip-action") {
      var whipDuration = Math.min(0.42, Math.max(0.12, span * 0.5));
      el = root.querySelector(".layer-sky");
      if (el) tl.fromTo(el, { x: -90, y: 0 }, { x: 0, y: 0, duration: whipDuration, ease: "power3.out" }, start);
      el = root.querySelector(".layer-props");
      if (el) tl.fromTo(el, { x: 170, y: 0 }, { x: 0, y: 0, duration: whipDuration, ease: "power3.out" }, start);
      el = root.querySelector(".layer-fg");
      if (el) tl.fromTo(el, { x: 260, y: 0 }, { x: 0, y: 0, duration: whipDuration, ease: "power3.out" }, start);
    } else if (template === "snap-closeup") {
      el = root.querySelector(".focus-ring-a");
      if (el) {
        tl.fromTo(
          el,
          { rotation: 0, scale: 0.92, transformOrigin: "50% 50%" },
          { rotation: 26, scale: 1.05, transformOrigin: "50% 50%", duration: commonDuration, ease: "sine.inOut" },
          start
        );
      }
      el = root.querySelector(".focus-ring-b");
      if (el) {
        tl.fromTo(
          el,
          { rotation: 0, scale: 1.08, transformOrigin: "50% 50%" },
          { rotation: -22, scale: 0.98, transformOrigin: "50% 50%", duration: commonDuration, ease: "sine.inOut" },
          start
        );
      }
    } else if (template === "orbit-high") {
      el = root.querySelector(".layer-sky");
      if (el) tl.fromTo(el, { x: -26, y: 0, rotation: 0 }, { x: 26, y: 0, rotation: 0, duration: commonDuration, ease: "sine.inOut" }, start);
      el = root.querySelector(".layer-props");
      if (el) tl.fromTo(el, { x: 58, y: 10, rotation: 0.8 }, { x: -58, y: -10, rotation: -0.8, duration: commonDuration, ease: "sine.inOut" }, start);
      el = root.querySelector(".layer-fg");
      if (el) tl.fromTo(el, { x: 92, y: 0 }, { x: -92, y: 0, duration: commonDuration, ease: "sine.inOut" }, start);
    } else if (template === "side-track") {
      el = root.querySelector(".layer-sky");
      if (el) tl.fromTo(el, { x: -22, y: 0 }, { x: 22, y: 0, duration: commonDuration, ease: "sine.inOut" }, start);
      el = root.querySelector(".layer-props");
      if (el) tl.fromTo(el, { x: -96, y: 0 }, { x: 96, y: -8, duration: commonDuration, ease: "sine.inOut" }, start);
      el = root.querySelector(".layer-fg");
      if (el) tl.fromTo(el, { x: -170, y: 0 }, { x: 170, y: 0, duration: commonDuration, ease: "sine.inOut" }, start);
    } else if (template === "drop-reveal") {
      var dropDuration = Math.min(0.62, Math.max(0.2, span * 0.5));
      el = root.querySelector(".avatar-wrap");
      if (el && start + dropDuration <= stop) {
        tl.fromTo(el, { x: 0, y: -340 }, { x: 0, y: 0, duration: dropDuration, ease: "bounce.out" }, start);
      }
      el = root.querySelector(".drop-arrow");
      if (el) {
        tl.fromTo(el, { x: 0, y: 0, scale: 1 }, { x: 0, y: 18, scale: 1.06, duration: commonDuration, ease: "sine.inOut" }, start);
      }
      el = root.querySelector(".layer-props");
      if (el) tl.fromTo(el, { x: 0, y: -16 }, { x: 0, y: 6, duration: commonDuration, ease: "sine.out" }, start);
    } else if (template === "pattern-interrupt") {
      el = root.querySelector(".chime");
      if (el) {
        var chimeDuration = Math.min(0.26, Math.max(0.1, stop - impact - 0.27));
        tl.fromTo(
          el,
          { scale: 0.35, rotation: -30, opacity: 0, transformOrigin: "50% 50%" },
          { scale: 1.0, rotation: 0, opacity: 1, transformOrigin: "50% 50%", duration: chimeDuration, ease: "back.out(2)" },
          impact
        );
      }
    } else if (template === "outro-freeze") {
      el = root.querySelector(".warning-frame");
      if (el) {
        tl.fromTo(el, { scale: 0.985 }, { scale: 1.015, duration: commonDuration, ease: "sine.inOut", transformOrigin: "50% 50%" }, start);
      }
      el = root.querySelector(".avatar-wrap");
      if (el) {
        var pulseStart = Math.max(start + span * 0.55, stop - 0.66);
        var half = (stop - pulseStart) / 2;
        if (half >= 0.08) {
          tl.fromTo(el, { scale: 1.0 }, { scale: 1.065, duration: half, ease: "power2.out", immediateRender: false, transformOrigin: "50% 60%" }, pulseStart);
          tl.to(el, { scale: 1.0, duration: half * 0.9, ease: "power2.inOut" }, pulseStart + half);
        }
      }
    }
    // Consume one deterministic value per scene so later random streams stay stable per beat.
    rng();
  }

  function applyShake(tl, el, fromTime, stop, rng, strength) {
    if (!el) return;
    var available = stop - fromTime - 0.02;
    if (available < 0.1) return;
    var steps = 6;
    var total = Math.min(available, 0.3);
    var cursor = fromTime;
    var remaining = total;
    for (var i = 0; i < steps; i += 1) {
      var left = steps - i;
      var stepDuration = i === steps - 1 ? remaining : Math.min(remaining - 0.03 * (left - 1), 0.05 + 0.008 * left);
      if (stepDuration < 0.02) stepDuration = remaining / left;
      var decay = (steps - i) / steps;
      var amplitude = (i === steps - 1) ? 0 : strength * 16 * decay * (0.75 + 0.5 * rng());
      var targetX = (i % 2 === 0 ? 1 : -1) * amplitude;
      var targetY = (i % 2 === 0 ? -1 : 1) * amplitude * 0.5 * (0.6 + 0.6 * rng());
      var targetRotation = (i % 2 === 0 ? 1 : -1) * amplitude * 0.04;
      tl.to(el, { x: targetX, y: targetY, rotation: targetRotation, duration: stepDuration, ease: "power1.out" }, cursor);
      cursor += stepDuration;
      remaining = Math.max(0, total - (cursor - fromTime));
    }
  }

  function applyEffects(tl, root, beat, start, stop, rng) {
    var flags = beat.effectFlags || [];
    var span = Math.max(0.12, stop - start);
    var impact = impactTime(beat, start, stop);
    var el;

    if (has(flags, "flash")) {
      el = root.querySelector(".fx-flash");
      if (el && impact + 0.24 <= stop) {
        tl.to(el, { opacity: 0.78, duration: 0.06, ease: "power2.out" }, impact);
        tl.to(el, { opacity: 0, duration: 0.18, ease: "power2.in" }, impact + 0.06);
      }
    }

    if (has(flags, "shake")) {
      applyShake(tl, root.querySelector(".camera-shake"), impact, stop, rng, beat.templateId === "whip-action" ? 1.25 : 1.0);
    }

    if (has(flags, "speedlines")) {
      var lines = root.querySelectorAll(".speedline");
      lines.forEach(function (line, index) {
        var delay = start + 0.02 + rng() * Math.min(0.22, span * 0.22);
        var available = stop - 0.02 - delay;
        if (available < 0.16) return;
        var shift = (index % 2 === 0 ? 1 : -1) * (150 + rng() * 190);
        var up = available * 0.7;
        var down = available - up;
        tl.to(line, { opacity: 0.72, x: shift, duration: up, ease: "power2.out" }, delay);
        tl.to(line, { opacity: 0, duration: down, ease: "power1.in" }, delay + up);
      });
    }

    var particles = root.querySelectorAll(".particle");
    particles.forEach(function (particle) {
      var kind = particle.getAttribute("data-particle-kind") || "stars";
      var delay = start + 0.06 + rng() * Math.min(0.32, span * 0.22);
      var available = stop - 0.02 - delay;
      if (available < 0.2) return;
      var dx = (rng() * 2 - 1) * 60;
      var dy = -100;
      var rot = (rng() * 2 - 1) * 50;
      var scale = 0.8 + rng() * 0.4;
      var ease = "sine.out";
      if (kind === "bubbles") {
        dx = (rng() * 2 - 1) * 48;
        dy = -(150 + rng() * 200);
      } else if (kind === "dust") {
        dx = (rng() * 2 - 1) * 150;
        dy = 20 + rng() * 130;
        ease = "power2.out";
      } else if (kind === "confetti") {
        dx = (rng() * 2 - 1) * 90;
        dy = 120 + rng() * 240;
        rot = 200 + rng() * 320;
        ease = "sine.in";
      } else {
        dx = (rng() * 2 - 1) * 36;
        dy = -(60 + rng() * 110);
      }
      var up = available * 0.8;
      var down = available - up;
      tl.to(particle, { opacity: 0.9, x: dx, y: dy, rotation: rot, scale: scale, duration: up, ease: ease }, delay);
      tl.to(particle, { opacity: 0, duration: down, ease: "power1.in" }, delay + up);
    });
  }

  function animateBadge(tl, root, start, stop) {
    var badge = root.querySelector(".ui-badge");
    if (!badge || start + 0.41 > stop) return;
    tl.fromTo(
      badge,
      { x: 0, y: -16, scale: 0.82, opacity: 0 },
      { x: 0, y: 0, scale: 1, opacity: 1, duration: 0.34, ease: "back.out(1.8)" },
      start + 0.05
    );
  }

  function animateAvatar(tl, root, beat, start, stop) {
    var rig = root.querySelector(".avatar-rig");
    if (!rig) return;
    var duration = Math.max(0.1, stop - start);
    var template = beat.templateId;
    var from = { x: 0, y: 10, scale: 1.0, rotation: 0 };
    var end = { x: 0, y: -10, scale: 1.025, rotation: 0, duration: duration, ease: "sine.inOut" };

    if (template === "hero-dolly") {
      from = { x: 0, y: 12, scale: 1.0, rotation: 0 };
      end = { x: 0, y: -12, scale: 1.025, rotation: 0, duration: duration, ease: "sine.inOut" };
    } else if (template === "whip-action") {
      from = { x: -26, y: 8, scale: 1.0, rotation: -3.2 };
      end = { x: 18, y: -6, scale: 1.02, rotation: 2.2, duration: duration, ease: "power2.out" };
    } else if (template === "snap-closeup") {
      from = { x: 0, y: 4, scale: 0.98, rotation: 0 };
      end = { x: 0, y: -4, scale: 1.05, rotation: 0, duration: duration, ease: "power2.out" };
    } else if (template === "orbit-high") {
      from = { x: 0, y: 8, scale: 1.0, rotation: -2 };
      end = { x: 0, y: -8, scale: 1.02, rotation: 2, duration: duration, ease: "sine.inOut" };
    } else if (template === "side-track") {
      from = { x: -22, y: 6, scale: 1.0, rotation: -2 };
      end = { x: 22, y: -6, scale: 1.02, rotation: 2, duration: duration, ease: "sine.inOut" };
    } else if (template === "drop-reveal") {
      from = { x: 0, y: 0, scale: 0.96, rotation: 0 };
      end = { x: 0, y: -8, scale: 1.03, rotation: 0, duration: duration, ease: "sine.out" };
    } else if (template === "pattern-interrupt") {
      from = { x: 0, y: 6, scale: 1.0, rotation: 0 };
      end = { x: 0, y: -4, scale: 1.035, rotation: 0, duration: duration, ease: "power2.out" };
    } else if (template === "outro-freeze") {
      from = { x: 0, y: 4, scale: 1.0, rotation: -1.2 };
      end = { x: 0, y: -4, scale: 1.025, rotation: 1.2, duration: duration, ease: "power2.out" };
    }
    tl.fromTo(rig, from, end, start);
  }

  function animateCaption(tl, caption) {
    var clip = document.getElementById(caption.clipId);
    if (!clip) return;
    var start = caption.start;
    var end = caption.end;
    var duration = end - start;
    if (!(duration > 0.02)) return;

    var inner = clip.querySelector(".cap-inner");
    if (inner) {
      var enter = Math.min(0.16, Math.max(0.05, duration * 0.42));
      tl.fromTo(
        inner,
        { x: 0, y: 26, scale: 0.9, opacity: 0 },
        { x: 0, y: 0, scale: 1, opacity: 1, duration: enter, ease: "back.out(1.7)" },
        start
      );
    }

    var words = clip.querySelectorAll(".cap-word");
    var timings = caption.words || [];
    words.forEach(function (wordEl, index) {
      var timing = timings[index];
      if (!timing) return;
      var wordStart = Math.max(start + 0.002, timing.start);
      var wordEnd = Math.min(end - 0.006, timing.end);
      var available = wordEnd - wordStart;
      if (available >= 0.12) {
        var up = Math.min(0.09, available * 0.42);
        var down = Math.min(available - up, Math.max(0.05, available * 0.38));
        if (up + down > available) down = available - up;
        tl.fromTo(
          wordEl,
          { scale: 1.0 },
          { scale: 1.16, duration: up, ease: "back.out(2.2)", immediateRender: false },
          wordStart
        );
        tl.to(wordEl, { scale: 1.0, duration: down, ease: "power1.out" }, wordStart + up);
      } else if (available >= 0.045) {
        tl.to(wordEl, { scale: 1.12, duration: available * 0.9, ease: "power2.out" }, wordStart);
      }
    });
  }

  function populateTimeline(tl, data) {
    var beats = data.beats || [];
    beats.forEach(function (beat) {
      var root = document.getElementById("scene-" + beat.beatId);
      if (!root) return;
      var start = beat.sceneStart;
      var end = beat.sceneEnd;
      var stop = end - 0.03;
      if (!(stop - start > 0.1)) return;
      var rng = mulberry32(hashString(data.slug + "|" + beat.beatId + "|" + beat.templateId + "|" + beat.motionPreset));
      animateCamera(tl, root.querySelector(".scene-world"), beat.motionPreset, start, stop);
      animateTemplate(tl, root, beat, start, stop, rng);
      applyEffects(tl, root, beat, start, stop, rng);
      animateBadge(tl, root, start, stop);
      animateAvatar(tl, root, beat, start, stop);
    });
    (data.captions || []).forEach(function (caption) {
      animateCaption(tl, caption);
    });
  }

  window.ShortRuntime = {
    populateTimeline: populateTimeline,
    _mulberry32: mulberry32,
    _hashString: hashString,
  };
})();
