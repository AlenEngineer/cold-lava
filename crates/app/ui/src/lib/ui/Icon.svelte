<!-- An icon from the sprite in index.html (`#i-<name>`). `size`: "" (16px) or "sm" (14px), as style.css's `.icon`. -->
<script>
  let { name, size = "", class: cls = "" } = $props();
</script>

<svg class={["icon", size, cls]} aria-hidden="true"><use href="#i-{name}" /></svg>
