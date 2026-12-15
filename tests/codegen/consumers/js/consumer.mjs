// Load the original file with the installed package. Do not classify generic
// binding exceptions as unit errors from their human-readable message.
try {
  await import("./" + process.argv[2]);
} catch (error) {
  if (error instanceof Error && error.message === "runtime-sentinel") {
    console.error("assertion_failed");
  } else if (typeof error === "string" || error?.constructor === Error) {
    console.error("gap:untyped exception");
  } else {
    throw error;
  }
}
