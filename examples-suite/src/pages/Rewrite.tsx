import {
  Anchor,
  Badge,
  Box,
  Button,
  Card,
  Code,
  Container,
  Group,
  NativeSelect,
  SimpleGrid,
  Stack,
  Text,
  Title,
} from "@mantine/core";
import { CodeHighlight } from "@mantine/code-highlight";
import { useState } from "react";
import {
  RECORDED_EXECUTION_DISCLOSURE,
  recordedTraces,
  rewriteExamples,
  type RecordedTrace,
  type RewriteExample,
} from "../data/rewriteExamples";

function RustExampleCard({ example }: { example: RewriteExample }) {
  return (
    <Card withBorder data-testid={`rewrite-example-${example.name}`}>
      <Stack gap="md">
        <Box>
          <Group justify="space-between" align="flex-start" mb="xs">
            <Title order={3}>{example.title}</Title>
            <Badge variant="light">{example.category}</Badge>
          </Group>
          <Text size="sm" c="dimmed">
            {example.description}
          </Text>
        </Box>

        <Group gap="xs">
          {example.features.length === 0 ? (
            <Badge color="gray">default features</Badge>
          ) : (
            example.features.map((feature) => (
              <Badge color="cyan" variant="light" key={feature}>
                {feature}
              </Badge>
            ))
          )}
        </Group>

        <Box>
          <Text size="sm" fw={600} mb="xs">
            Rust excerpt
          </Text>
          <CodeHighlight code={example.code} language="rust" withCopyButton />
        </Box>

        <Box>
          <Text size="sm" fw={600} mb="xs">
            Exact command
          </Text>
          <CodeHighlight code={example.command} language="bash" withCopyButton />
        </Box>

        <Box>
          <Text size="sm" fw={600} mb="xs">
            Recorded output
          </Text>
          <CodeHighlight code={example.output} language="text" withCopyButton />
        </Box>

        <Group justify="space-between" align="center">
          <Code>{example.sourcePath}</Code>
          <Button
            component="a"
            href={example.sourceUrl}
            target="_blank"
            rel="noreferrer"
            variant="light"
            size="xs"
          >
            Full Rust source
          </Button>
        </Group>
      </Stack>
    </Card>
  );
}

function RecordedTraceViewer({ trace }: { trace: RecordedTrace }) {
  const [stepIndex, setStepIndex] = useState(0);
  const step = trace.steps[stepIndex];

  return (
    <Card withBorder>
      <Stack gap="md">
        <Box>
          <Title order={3}>{trace.title}</Title>
          <Text size="sm" c="dimmed">
            Source: {trace.sourceExample}
          </Text>
        </Box>
        <CodeHighlight code={trace.command} language="bash" withCopyButton />
        <Text size="sm" c="yellow">
          {RECORDED_EXECUTION_DISCLOSURE}
        </Text>
        <Group justify="space-between">
          <Button
            aria-label="Previous step"
            variant="default"
            disabled={stepIndex === 0}
            onClick={() => setStepIndex((current) => Math.max(0, current - 1))}
          >
            Previous
          </Button>
          <Text role="status" aria-live="polite" size="sm" fw={600}>
            Step {stepIndex + 1} of {trace.steps.length}: {step.title}
          </Text>
          <Button
            aria-label="Next step"
            disabled={stepIndex === trace.steps.length - 1}
            onClick={() =>
              setStepIndex((current) =>
                Math.min(trace.steps.length - 1, current + 1),
              )
            }
          >
            Next
          </Button>
        </Group>
        <CodeHighlight code={step.term} language="text" />
        <Text>{step.explanation}</Text>
      </Stack>
    </Card>
  );
}

export function Rewrite() {
  const [traceName, setTraceName] = useState(recordedTraces[0].sourceExample);
  const trace =
    recordedTraces.find((candidate) => candidate.sourceExample === traceName) ??
    recordedTraces[0];

  return (
    <Container size="xl" py="xl">
      <Stack gap="xl">
        <Box>
          <Title order={1} mb="sm">
            Thue: Inverse Rewriting
          </Title>
          <Text size="lg" c="dimmed" mb="md">
            Amari 0.25.0 explores terms as relations: backward predecessors,
            replayable witnesses, exact residuals, regular tree languages,
            completion, solver evidence, and hybrid guidance.
          </Text>
          <Text c="yellow" fw={600} mb="sm">
            {RECORDED_EXECUTION_DISCLOSURE}
          </Text>
          <Text size="sm">
            The examples below are real Rust programs from the completed
            feature branch. The suite presents their source, exact commands,
            and recorded output; it does not emulate the rewrite engine in
            TypeScript or claim WebAssembly bindings.
          </Text>
          <Anchor
            href="https://github.com/Industrial-Algebra/Amari/blob/develop/amari-rewrite/README.md"
            target="_blank"
            rel="noreferrer"
            mt="sm"
            display="inline-block"
          >
            Complete feature and example matrix in the crate README
          </Anchor>
        </Box>

        <Box>
          <Title order={2} mb="md">
            Recorded execution traces
          </Title>
          <NativeSelect
            label="Recorded trace"
            value={traceName}
            data={recordedTraces.map((candidate) => ({
              value: candidate.sourceExample,
              label: candidate.title,
            }))}
            onChange={(event) => setTraceName(event.currentTarget.value)}
            mb="md"
          />
          <RecordedTraceViewer key={trace.sourceExample} trace={trace} />
        </Box>

        <Box>
          <Title order={2} mb="md">
            Runnable Rust examples
          </Title>
          <SimpleGrid cols={{ base: 1, xl: 2 }} spacing="lg">
            {rewriteExamples.map((example) => (
              <RustExampleCard key={example.name} example={example} />
            ))}
          </SimpleGrid>
        </Box>
      </Stack>
    </Container>
  );
}
