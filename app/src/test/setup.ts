import "@testing-library/jest-dom/vitest";
import { cleanup } from "@testing-library/react";
import { afterEach } from "vitest";

// Testing Library only cleans up on its own when vitest globals are on
afterEach(cleanup);

// jsdom has no layout: moved rows and season headers scroll into view in the app
Element.prototype.scrollIntoView = () => {};
