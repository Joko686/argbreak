// Fixture program. Its help pages are committed next to it, see README.md.
const { Command, Option } = require('commander');

const program = new Command();
program
  .name('gizmo')
  .description('Manage gizmos.')
  .version('1.9.0', '-V, --version')
  .option('-v, --verbose', 'say more')
  .option('--config <file>', 'settings file', 'gizmo.toml')
  .configureHelp({ showGlobalOptions: true });

program
  .command('init')
  .alias('new')
  .description('create a project')
  .argument('<name>', 'project name')
  .argument('[dir]', 'where to put it', '.')
  .addOption(new Option('-t, --template <kind>', 'what to create').choices(['bin', 'lib']).default('bin'))
  .option('--no-color', 'plain output')
  .option('-f, --force', 'overwrite files')
  .action(() => {});

program
  .command('run')
  .description('run a project')
  .argument('<script>', 'script to run')
  .argument('[args...]', 'passed to the script')
  .requiredOption('--name <name>', 'which project')
  .addOption(new Option('-j, --jobs <n>', 'parallel jobs').default(4).env('GIZMO_JOBS'))
  .option('--debug [area]', 'print details')
  .option('--tag <tags...>', 'add tags')
  .addOption(new Option('--mode <mode>', 'which checks to run, with a description long enough that commander wraps it onto the next line').choices(['fast', 'safe', 'paranoid']).default('safe'))
  .addOption(new Option('--old', 'deprecated: use --mode'))
  .action(() => {});

program.parse();
