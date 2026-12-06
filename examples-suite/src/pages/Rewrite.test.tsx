import { describe, expect, it } from "vitest";
import { act, render, screen } from "../test/test-utils";
import userEvent from "@testing-library/user-event";
import { Rewrite } from "./Rewrite";
import {
  RECORDED_EXECUTION_DISCLOSURE,
  rewriteExamples,
} from "../data/rewriteExamples";

describe("Thue rewrite examples", () => {
  it("renders the Thue title and all eight real Rust examples", () => {
    render(<Rewrite />);

    expect(
      screen.getByRole("heading", { name: "Thue: Inverse Rewriting" }),
    ).toBeInTheDocument();
    expect(rewriteExamples).toHaveLength(8);
    for (const example of rewriteExamples) {
      expect(
        screen.getByRole("heading", { name: example.title }),
      ).toBeInTheDocument();
    }
    const sourceLinks = screen.getAllByRole("link", {
      name: "Full Rust source",
    });
    expect(sourceLinks).toHaveLength(8);
    rewriteExamples.forEach((example, index) => {
      expect(sourceLinks[index]).toHaveAttribute("href", example.sourceUrl);
      expect(screen.getAllByText(example.command).length).toBeGreaterThan(0);
    });
    expect(screen.queryByRole("button", { name: "Run" })).not.toBeInTheDocument();
  });

  it("shows exact Cargo commands and the recorded-execution disclosure", () => {
    render(<Rewrite />);

    expect(
      screen.getByText(
        "env -u Z3_SRC_SOURCE_DIR cargo +stable run -p amari-rewrite --example z3_completion_synthesis --features smt,completion",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(
        "cargo +stable run -p amari-rewrite --example hybrid_guidance --features network,holographic-guidance",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getAllByText(RECORDED_EXECUTION_DISCLOSURE).length,
    ).toBeGreaterThan(0);
  });

  it("steps through the recorded backward-search trace with bounded controls", async () => {
    const user = userEvent.setup();
    render(<Rewrite />);

    expect(screen.getByRole("status")).toHaveTextContent("Step 1 of 4: Target");
    expect(screen.getByRole("button", { name: "Previous step" })).toBeDisabled();
    expect(screen.queryByText("add(a, zero)")).not.toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Next step" }));
    expect(screen.getByRole("status")).toHaveTextContent(
      "Step 2 of 4: Backward predecessor",
    );
    expect(screen.getByText("add(a, zero)")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Next step" }));
    expect(screen.getByRole("status")).toHaveTextContent(
      "Step 3 of 4: Two-sided source",
    );
    expect(screen.getByText("h(add(a, zero))")).toBeInTheDocument();

    await user.click(screen.getByRole("button", { name: "Next step" }));
    expect(screen.getByRole("status")).toHaveTextContent(
      "Step 4 of 4: Actual two-sided meeting",
    );
    expect(screen.getByText("h(a)")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Next step" })).toBeDisabled();

    await user.click(screen.getByRole("button", { name: "Previous step" }));
    expect(screen.getByRole("status")).toHaveTextContent(
      "Step 3 of 4: Two-sided source",
    );
  });

  it("switches to the recorded residual replay trace", async () => {
    const user = userEvent.setup();
    render(<Rewrite />);

    await user.selectOptions(
      screen.getByLabelText("Recorded trace"),
      "residual_roundtrip",
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "Step 1 of 3: Original source",
    );
    expect(screen.getByText("f(a, b)")).toBeInTheDocument();
  });

  it("renders the page through the registered /rewrite route", async () => {
    document.body.innerHTML = '<div id="root"></div>';
    const { router } = await import("../main");

    await act(async () => {
      await router.navigate("/rewrite");
    });

    expect(
      await screen.findByRole("heading", { name: "Thue: Inverse Rewriting" }),
    ).toBeInTheDocument();
  });
});
